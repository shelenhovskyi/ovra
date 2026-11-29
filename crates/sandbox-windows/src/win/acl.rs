//! ACEs on files and folders: the grants and denies of a plan. Each is one
//! explicit, inheritable ACE added to what is there; Windows writes the
//! inherited copy into everything below a folder.

use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GENERIC_ALL, GENERIC_WRITE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    DENY_ACCESS, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    INHERIT_ONLY_ACE, PSECURITY_DESCRIPTOR, PSID, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_APPEND_DATA, FILE_DELETE_CHILD,
    FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_WRITE_ATTRIBUTES,
    FILE_WRITE_DATA, FILE_WRITE_EA, WRITE_DAC, WRITE_OWNER,
};

use super::{Sid, wide};
use crate::plan::Right;

/// What a deny takes away: every way to change the entry, its ACL or its
/// owner, or to put something new inside it.
const DENIED: u32 = FILE_WRITE_DATA
    | FILE_ADD_FILE
    | FILE_APPEND_DATA
    | FILE_ADD_SUBDIRECTORY
    | FILE_WRITE_EA
    | FILE_WRITE_ATTRIBUTES
    | DELETE
    | FILE_DELETE_CHILD
    | WRITE_DAC
    | WRITE_OWNER;

/// The access mask of `right`. Modify has no delete-child: a protected
/// entry must not be removable through its parent.
fn mask(right: Right) -> u32 {
    match right {
        Right::Modify => FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE,
        Right::Read => FILE_GENERIC_READ,
        Right::ReadExecute => FILE_GENERIC_READ | FILE_GENERIC_EXECUTE,
    }
}

/// Gives `sid` `right` on `path` (and what is in it).
pub(crate) fn grant(path: &Path, sid: &Sid, right: Right) -> std::io::Result<()> {
    add(path, sid, mask(right), GRANT_ACCESS)
}

/// Denies `sid` every change to `path` (and what is in it).
pub(crate) fn deny(path: &Path, sid: &Sid) -> std::io::Result<()> {
    add(path, sid, DENIED, DENY_ACCESS)
}

fn add(path: &Path, sid: &Sid, mask: u32, mode: i32) -> std::io::Result<()> {
    let name = wide(path.as_os_str());
    let fail = |code: u32| {
        Err(std::io::Error::other(format!(
            "changing the ACL of {}: {}",
            path.display(),
            std::io::Error::from_raw_os_error(code as i32)
        )))
    };
    // SAFETY: every pointer is valid for the call; the descriptor and the
    // new ACL are freed with LocalFree as the API asks.
    unsafe {
        let mut old: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let code = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut old,
            std::ptr::null_mut(),
            &mut descriptor,
        );
        if code != ERROR_SUCCESS {
            return fail(code);
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: mask,
            grfAccessMode: mode,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: 0,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid.as_ptr().cast(),
            },
        };
        let mut new: *mut ACL = std::ptr::null_mut();
        let code = SetEntriesInAclW(1, &entry, old, &mut new);
        LocalFree(descriptor);
        if code != ERROR_SUCCESS {
            return fail(code);
        }
        let code = SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            new,
            std::ptr::null(),
        );
        LocalFree(new.cast());
        if code != ERROR_SUCCESS {
            return fail(code);
        }
    }
    Ok(())
}

/// Every right that changes an entry, its ACL or its owner, generic ones
/// too.
const CHANGES: u32 = DENIED | GENERIC_WRITE | GENERIC_ALL;
/// The world's SID: a restricting SID of every session's token.
const EVERYONE: &str = "S-1-1-0";
const ALLOWED: u8 = 0;
const DENIED_TYPE: u8 = 1;
const ALLOWED_CALLBACK: u8 = 9;
const REPARSE_POINT: u32 = 0x400;

/// The first entry in `root` (itself included) that a session holding
/// `session` among its restricting SIDs could change despite the deny
/// [`deny`] put on `root`: one whose ACL lets Everyone change it before
/// any deny of `session` does (an explicit ACE on a file comes before an
/// inherited deny), or that has no ACL at all (a FAT drive). Links and
/// junctions are checked, not followed. A walk past `limit` entries
/// counts as found, so a session never starts unchecked.
pub(crate) fn changeable(
    root: &Path,
    session: &Sid,
    limit: usize,
) -> std::io::Result<Option<std::path::PathBuf>> {
    use std::os::windows::fs::MetadataExt as _;
    let everyone = Sid::parse(EVERYONE)?;
    // Long paths need the `\\?\` form for the ACL calls.
    let start = if root.as_os_str().to_string_lossy().starts_with(r"\\") {
        root.to_path_buf()
    } else {
        std::path::PathBuf::from(format!(r"\\?\{}", root.display()))
    };
    let mut stack = vec![start];
    let mut seen = 0usize;
    while let Some(path) = stack.pop() {
        seen += 1;
        if seen > limit || open_to(&path, &everyone, session)? {
            return Ok(Some(path));
        }
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0 {
            for entry in std::fs::read_dir(&path)? {
                stack.push(entry?.path());
            }
        }
    }
    Ok(None)
}

/// Whether `path`'s ACL lets `everyone` change it before a deny of
/// `session` takes those rights away. ACEs apply in order: the first that
/// grants or denies a right decides it.
fn open_to(path: &Path, everyone: &Sid, session: &Sid) -> std::io::Result<bool> {
    let name = wide(path.as_os_str());
    // SAFETY: the descriptor is freed with LocalFree; every ACE pointer
    // comes from GetAce on the ACL inside it and is read within its size.
    unsafe {
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let code = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        );
        if code != ERROR_SUCCESS {
            return Err(std::io::Error::other(format!(
                "reading the ACL of {}: {}",
                path.display(),
                std::io::Error::from_raw_os_error(code as i32)
            )));
        }
        let open = if dacl.is_null() {
            true
        } else {
            let mut denied = 0u32;
            let mut open = false;
            for index in 0..u32::from((*dacl).AceCount) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace) == 0 {
                    open = true;
                    break;
                }
                let header = &*ace.cast::<ACE_HEADER>();
                if u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0 {
                    continue;
                }
                let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
                let sid: PSID = (&raw const ace.SidStart).cast_mut().cast();
                match header.AceType {
                    DENIED_TYPE if EqualSid(sid, session.as_ptr()) != 0 => denied |= ace.Mask,
                    ALLOWED | ALLOWED_CALLBACK
                        if EqualSid(sid, everyone.as_ptr()) != 0
                            && ace.Mask & CHANGES & !denied != 0 =>
                    {
                        open = true;
                        break;
                    }
                    _ => {}
                }
            }
            open
        };
        LocalFree(descriptor);
        Ok(open)
    }
}
