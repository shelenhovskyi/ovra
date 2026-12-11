//! Claude accounts: configuration folders with their own sign-in, one per
//! account, which `claude` gets as `CLAUDE_CONFIG_DIR` (ADR 0006). The core
//! keeps the list and decides which account a session runs with; the
//! runtime checks each one.

use std::path::{Component, Path, PathBuf};

use super::requests::Ctx;
use crate::protocol::agents::{
    Account, AccountState, AccountsOverview, AgentKind, AgentSettings, DEFAULT_ACCOUNT,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};

type Result<T> = std::result::Result<T, ProtocolError>;

/// Longest account name, in characters.
const MAX_NAME: usize = 60;

/// What a session runs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chosen {
    /// `None` for the default account.
    pub(crate) id: Option<String>,
    pub(crate) executable: Option<String>,
    pub(crate) config_dir: Option<String>,
}

/// The account a session of `project` runs with: `explicit` if given (it
/// must exist), else the project's, else the one every project starts
/// with, else the built-in default. A project's or the default account
/// that was removed meanwhile counts as unset.
pub(crate) fn choose(
    settings: &AgentSettings,
    project: &ProjectId,
    explicit: Option<&str>,
) -> Result<Chosen> {
    let account = match explicit {
        Some(id) => settings.account(Some(id)).ok_or_else(|| missing(id))?,
        None => settings
            .project_accounts
            .get(project)
            .and_then(|id| settings.account(Some(id)))
            .or_else(|| default_of(settings))
            .unwrap_or_else(|| {
                settings
                    .account(None)
                    .unwrap_or_else(Account::default_account)
            }),
    };
    Ok(Chosen {
        executable: settings.claude_path.clone(),
        config_dir: account.config_dir.clone(),
        id: (account.id != DEFAULT_ACCOUNT).then_some(account.id),
    })
}

/// The account every project starts with, if one was chosen and exists.
fn default_of(settings: &AgentSettings) -> Option<Account> {
    settings
        .default_account
        .as_deref()
        .and_then(|id| settings.account(Some(id)))
}

/// The account `id`, which must exist.
pub(crate) fn get(settings: &AgentSettings, id: &str) -> Result<Account> {
    settings.account(Some(id)).ok_or_else(|| missing(id))
}

fn missing(id: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::NotFound,
        format!("there is no Claude account {id:?}; it may have been removed"),
    )
}

/// Every account checked by the runtime, the folders it found that no
/// account uses, and `project`'s account.
pub(crate) async fn overview(
    ctx: &Ctx<'_>,
    project: Option<&ProjectId>,
) -> Result<AccountsOverview> {
    if let Some(project) = project {
        ctx.projects.get(project)?;
    }
    // Settings saved before new projects followed the person's picks.
    if unsettled(&ctx.projects.agent_settings()?) {
        let known = known(ctx)?;
        super::change_settings(ctx.projects, |s| {
            settle(s, &known);
            Ok(())
        })?;
    }
    let settings = ctx.projects.agent_settings()?;
    let mut accounts = Vec::new();
    for account in settings.all_accounts() {
        let setup = ctx
            .runtime
            .setup(
                AgentKind::Claude,
                settings.claude_path.clone().map(PathBuf::from),
                account.config_dir.as_ref().map(PathBuf::from),
            )
            .await;
        accounts.push(AccountState { account, setup });
    }
    let used: Vec<PathBuf> = accounts
        .iter()
        .filter_map(|a| a.account.config_dir.as_ref().map(PathBuf::from))
        .collect();
    let found = ctx
        .runtime
        .config_dirs()
        .await
        .into_iter()
        .filter(|dir| !used.contains(dir))
        .map(|dir| dir.to_string_lossy().into_owned())
        .collect();
    let project_account = project
        .and_then(|p| settings.project_accounts.get(p))
        .filter(|id| settings.account(Some(id)).is_some())
        .cloned();
    let default_account = default_of(&settings)
        .map(|a| a.id)
        .filter(|id| id != DEFAULT_ACCOUNT);
    Ok(AccountsOverview {
        accounts,
        found,
        project_account,
        default_account,
    })
}

/// Every project the person added.
pub(crate) fn known(ctx: &Ctx<'_>) -> Result<Vec<ProjectId>> {
    Ok(ctx.projects.list()?.into_iter().map(|p| p.id).collect())
}

/// Adds `account` (an empty id) or renames the one with its id: an
/// account's folder holds its conversations, so it never changes.
pub(crate) fn save(settings: &mut AgentSettings, mut account: Account) -> Result<()> {
    account.name = account.name.trim().to_owned();
    if account.name.is_empty() {
        return Err(bad("the account needs a name"));
    }
    if account.name.chars().count() > MAX_NAME {
        return Err(bad(&format!(
            "the account name is longer than {MAX_NAME} characters"
        )));
    }
    account.config_dir = folder(account.config_dir.as_deref())?;
    let default = account.id == DEFAULT_ACCOUNT;
    if default && account.config_dir.is_some() {
        return Err(bad(
            "the default account uses Claude Code's own folder; add another account for a different folder",
        ));
    }
    if !default && account.config_dir.is_none() {
        return Err(bad("the account needs its configuration folder"));
    }
    if let Some(dir) = &account.config_dir {
        let taken = settings
            .all_accounts()
            .into_iter()
            .find(|a| a.id != account.id && a.config_dir.as_ref() == Some(dir));
        if let Some(other) = taken {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("the account {:?} already uses {dir}", other.name),
            ));
        }
    }
    if account.id.is_empty() {
        account.id = new_id(settings);
        settings.accounts.push(account);
        return Ok(());
    }
    if let Some(saved) = settings.accounts.iter_mut().find(|a| a.id == account.id) {
        if saved.config_dir != account.config_dir {
            return Err(bad(
                "an account's folder cannot change: its sessions live there; add another account instead",
            ));
        }
        *saved = account;
    } else if default {
        settings.accounts.insert(0, account);
    } else {
        return Err(missing(&account.id));
    }
    Ok(())
}

/// Removes the account `id`; projects that used it go back to the default.
pub(crate) fn remove(settings: &mut AgentSettings, id: &str) -> Result<()> {
    if id == DEFAULT_ACCOUNT {
        return Err(bad("the default account cannot be removed"));
    }
    let before = settings.accounts.len();
    settings.accounts.retain(|a| a.id != id);
    if settings.accounts.len() == before {
        return Err(missing(id));
    }
    settings.project_accounts.retain(|_, account| account != id);
    if settings.default_account.as_deref() == Some(id) {
        settings.default_account = None;
    }
    Ok(())
}

/// Sets the account every project starts with. The built-in account is
/// kept as a choice (`Some`), so that a later pick in one project does not
/// take its place ([`settle`]); `None` clears the choice.
pub(crate) fn set_default(settings: &mut AgentSettings, account: Option<String>) -> Result<()> {
    if let Some(id) = &account {
        settings.account(Some(id)).ok_or_else(|| missing(id))?;
    }
    settings.default_account = account;
    Ok(())
}

/// Whether [`settle`] would choose the account new projects start with:
/// the person never chose one but picked accounts in projects.
pub(crate) fn unsettled(settings: &AgentSettings) -> bool {
    default_of(settings).is_none() && !settings.project_accounts.is_empty()
}

/// Chooses the account every project starts with from the person's own
/// picks when they never chose one: the account most of their projects
/// picked (none on a tie). A project that picked no account (`known` and
/// not listed) is kept on the account it ran with until now, so only
/// projects added from now on start with the chosen one. Before this, a
/// person who picked Work in every project still had each new project
/// start with the built-in account and bill their personal plan.
pub(crate) fn settle(settings: &mut AgentSettings, known: &[ProjectId]) {
    if !unsettled(settings) {
        return;
    }
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for id in settings.project_accounts.values() {
        if settings.account(Some(id)).is_some() {
            *counts.entry(id.as_str()).or_default() += 1;
        }
    }
    let most = counts.values().copied().max().unwrap_or(0);
    let mut top = counts.iter().filter(|(_, n)| **n == most);
    let (Some((&chosen, _)), None) = (top.next(), top.next()) else {
        return;
    };
    let chosen = chosen.to_owned();
    // Unlisted projects followed the built-in account: keep them on it.
    for project in known {
        settings
            .project_accounts
            .entry(project.clone())
            .or_insert_with(|| DEFAULT_ACCOUNT.to_owned());
    }
    settings.default_account = Some(chosen);
}

/// Sets `project`'s own account, kept even when it is the built-in default
/// (another account may be every project's default); `None` clears it.
pub(crate) fn set_project(
    settings: &mut AgentSettings,
    project: &ProjectId,
    account: Option<String>,
) -> Result<()> {
    match account {
        Some(id) => {
            settings.account(Some(&id)).ok_or_else(|| missing(&id))?;
            settings.project_accounts.insert(project.clone(), id);
        }
        None => {
            settings.project_accounts.remove(project);
        }
    }
    Ok(())
}

/// `account-1`, `account-2`, ...: the first number no account has.
fn new_id(settings: &AgentSettings) -> String {
    (1..)
        .map(|n| format!("account-{n}"))
        .find(|id| settings.accounts.iter().all(|a| &a.id != id))
        .unwrap_or_default()
}

/// A configuration folder the user typed: empty is none; otherwise a full
/// path without `.` or `..` whose folder name starts with `.claude` (not
/// `~/.claude` itself, the default account's), such as
/// `/Users/you/.claude-work`. Any other folder could hold the person's
/// secrets or a project an agent writes, and `claude` runs with it. The
/// sandbox also checks that it sits right in the home folder.
fn folder(path: Option<&str>) -> Result<Option<String>> {
    let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let path = path.trim_end_matches(['/', '\\']);
    let parsed = Path::new(path);
    if !parsed.is_absolute() {
        return Err(bad(&format!(
            "the configuration folder must be a full path, such as /Users/you/.claude-work, not {path}"
        )));
    }
    let tidy = parsed
        .components()
        .all(|c| !matches!(c, Component::CurDir | Component::ParentDir));
    let name = parsed
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !tidy || !name.starts_with(".claude") || name == ".claude" {
        return Err(bad(&format!(
            "{path} is not a Claude account's folder: use the folder in your home folder whose name starts with .claude, such as /Users/you/.claude-work"
        )));
    }
    Ok(Some(path.to_owned()))
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> Account {
        Account {
            provider: crate::protocol::agents::AgentKind::Claude,
            id: String::new(),
            name: " Work ".into(),
            config_dir: Some(crate::test_path!("/home/me/.claude-work/").into()),
        }
    }

    #[test]
    fn an_added_account_gets_an_id_and_a_clean_folder() {
        let mut settings = AgentSettings::default();
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        let all = settings.all_accounts();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], Account::default_account());
        assert_eq!(all[1].id, "account-1");
        assert_eq!(all[1].name, "Work");
        assert_eq!(
            all[1].config_dir.as_deref(),
            Some(crate::test_path!("/home/me/.claude-work"))
        );
        let mut again = work();
        again.config_dir = Some(crate::test_path!("/home/me/.claude-other").into());
        save(&mut settings, again).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(settings.accounts[1].id, "account-2");
    }

    #[test]
    fn bad_accounts_are_refused() {
        let mut settings = AgentSettings::default();
        let refused = |settings: &mut AgentSettings, account: Account| {
            save(settings, account).err().map(|e| e.message)
        };
        let mut relative = work();
        relative.config_dir = Some("~/.claude-work".into());
        assert!(refused(&mut settings, relative).is_some_and(|m| m.contains("full path")));
        let mut up = work();
        up.config_dir = Some(crate::test_path!("/home/me/../other").into());
        assert!(refused(&mut settings, up).is_some());
        // Only a `.claude…` folder: never one that may hold secrets or a
        // project, and not the default account's own.
        for path in [
            crate::test_path!("/"),
            crate::test_path!("/home/me"),
            crate::test_path!("/home/me/Documents"),
            crate::test_path!("/home/me/proj/x"),
            crate::test_path!("/home/me/.ssh"),
            crate::test_path!("/home/me/.claude"),
        ] {
            let mut odd = work();
            odd.config_dir = Some(path.into());
            assert!(
                refused(&mut settings, odd).is_some_and(|m| m.contains(".claude")),
                "{path}"
            );
        }
        let mut none = work();
        none.config_dir = None;
        assert!(refused(&mut settings, none).is_some_and(|m| m.contains("folder")));
        let mut nameless = work();
        nameless.name = "  ".into();
        assert!(refused(&mut settings, nameless).is_some());
        let mut default = work();
        default.id = DEFAULT_ACCOUNT.into();
        assert!(refused(&mut settings, default).is_some_and(|m| m.contains("default")));
        let mut unknown = work();
        unknown.id = "account-9".into();
        assert!(refused(&mut settings, unknown).is_some());
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        let twice = save(&mut settings, work()).err();
        assert_eq!(twice.map(|e| e.code), Some(ErrorCode::Conflict));
        // Renaming keeps the folder; moving it would lose its sessions.
        let mut renamed = work();
        renamed.id = "account-1".into();
        renamed.name = "Job".into();
        save(&mut settings, renamed.clone()).unwrap_or_else(|e| panic!("{e:?}"));
        renamed.config_dir = Some(crate::test_path!("/home/me/.claude-job").into());
        assert!(refused(&mut settings, renamed).is_some_and(|m| m.contains("cannot change")));
    }

    #[test]
    fn the_default_account_can_be_renamed_but_not_removed() {
        let mut settings = AgentSettings::default();
        let mut personal = Account::default_account();
        personal.name = "Personal".into();
        save(&mut settings, personal).unwrap_or_else(|e| panic!("{e:?}"));
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        let names: Vec<_> = settings
            .all_accounts()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Personal", "Work"]);
        assert!(remove(&mut settings, DEFAULT_ACCOUNT).is_err());
        assert!(remove(&mut settings, "account-9").is_err());
    }

    #[test]
    fn a_session_runs_with_the_chosen_then_the_projects_then_the_default_account() {
        let mut settings = AgentSettings {
            claude_path: Some("/bin/claude".into()),
            ..AgentSettings::default()
        };
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        let project = ProjectId("p1".into());
        let chosen = |s: &AgentSettings, explicit: Option<&str>| {
            choose(s, &project, explicit).unwrap_or_else(|e| panic!("{e:?}"))
        };
        assert_eq!(
            chosen(&settings, None),
            Chosen {
                id: None,
                executable: Some("/bin/claude".into()),
                config_dir: None
            }
        );
        let work = chosen(&settings, Some("account-1"));
        assert_eq!(work.id.as_deref(), Some("account-1"));
        assert_eq!(
            work.config_dir.as_deref(),
            Some(crate::test_path!("/home/me/.claude-work"))
        );
        assert!(choose(&settings, &project, Some("gone")).is_err());

        set_project(&mut settings, &project, Some("account-1".into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(chosen(&settings, None).id.as_deref(), Some("account-1"));
        assert_eq!(chosen(&settings, Some(DEFAULT_ACCOUNT)).id, None);
        assert!(set_project(&mut settings, &project, Some("gone".into())).is_err());

        // Removing the account sends the project back to the default.
        remove(&mut settings, "account-1").unwrap_or_else(|e| panic!("{e:?}"));
        assert!(settings.project_accounts.is_empty());
        assert_eq!(chosen(&settings, None).id, None);
    }

    #[test]
    fn every_project_starts_with_the_default_account_unless_it_has_its_own() {
        let mut settings = AgentSettings::default();
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        let (one, two) = (ProjectId("p1".into()), ProjectId("p2".into()));
        let id = |s: &AgentSettings, p: &ProjectId| {
            choose(s, p, None).unwrap_or_else(|e| panic!("{e:?}")).id
        };
        assert!(set_default(&mut settings, Some("gone".into())).is_err());
        set_default(&mut settings, Some("account-1".into())).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(id(&settings, &one).as_deref(), Some("account-1"));
        assert_eq!(id(&settings, &two).as_deref(), Some("account-1"));

        // A project may keep the built-in account although Work is the default.
        set_project(&mut settings, &two, Some(DEFAULT_ACCOUNT.into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(id(&settings, &two), None);
        assert_eq!(id(&settings, &one).as_deref(), Some("account-1"));

        // Kept across a restart.
        let saved = serde_json::to_string(&settings).unwrap_or_else(|e| panic!("{e}"));
        let loaded: AgentSettings = serde_json::from_str(&saved).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id(&loaded, &one).as_deref(), Some("account-1"));

        // Choosing the built-in account is kept as a choice.
        set_default(&mut settings, Some(DEFAULT_ACCOUNT.into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(settings.default_account.as_deref(), Some(DEFAULT_ACCOUNT));
        assert!(!unsettled(&settings));
        set_default(&mut settings, Some("account-1".into())).unwrap_or_else(|e| panic!("{e:?}"));
        remove(&mut settings, "account-1").unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(settings.default_account, None);
        assert_eq!(id(&settings, &one), None);
    }

    #[test]
    fn new_projects_start_with_the_account_the_person_picks_not_the_built_in_one() {
        let (old, picked, added) = (
            ProjectId("old".into()),
            ProjectId("picked".into()),
            ProjectId("added".into()),
        );
        let known = [old.clone(), picked.clone()];
        let id = |s: &AgentSettings, p: &ProjectId| {
            choose(s, p, None).unwrap_or_else(|e| panic!("{e:?}")).id
        };
        let mut settings = AgentSettings::default();
        save(&mut settings, work()).unwrap_or_else(|e| panic!("{e:?}"));
        // Nothing picked yet: nothing to settle.
        settle(&mut settings, &known);
        assert_eq!(settings.default_account, None);

        // The person picks Work in one project: projects added later start with it,
        // the one that ran with the built-in account keeps it.
        set_project(&mut settings, &picked, Some("account-1".into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        settle(&mut settings, &known);
        assert_eq!(id(&settings, &added).as_deref(), Some("account-1"));
        assert_eq!(id(&settings, &picked).as_deref(), Some("account-1"));
        assert_eq!(id(&settings, &old), None);

        // Once chosen, a later pick elsewhere does not move it.
        set_project(&mut settings, &old, Some(DEFAULT_ACCOUNT.into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        settle(&mut settings, &known);
        assert_eq!(id(&settings, &added).as_deref(), Some("account-1"));

        // A person who chose the built-in account keeps new projects on it.
        let mut chose = AgentSettings::default();
        save(&mut chose, work()).unwrap_or_else(|e| panic!("{e:?}"));
        set_default(&mut chose, Some(DEFAULT_ACCOUNT.into())).unwrap_or_else(|e| panic!("{e:?}"));
        set_project(&mut chose, &picked, Some("account-1".into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        settle(&mut chose, &known);
        assert_eq!(id(&chose, &added), None);

        // Saved settings: the account most projects picked; a tie chooses nothing.
        let mut saved = AgentSettings::default();
        save(&mut saved, work()).unwrap_or_else(|e| panic!("{e:?}"));
        saved
            .project_accounts
            .insert(old.clone(), DEFAULT_ACCOUNT.into());
        saved
            .project_accounts
            .insert(picked.clone(), "account-1".into());
        let mut tie = saved.clone();
        settle(&mut tie, &known);
        assert_eq!(tie.default_account, None);
        saved
            .project_accounts
            .insert(added.clone(), "account-1".into());
        settle(&mut saved, &known);
        assert_eq!(saved.default_account.as_deref(), Some("account-1"));
        assert_eq!(id(&saved, &old), None);
    }

    #[test]
    fn settings_saved_before_accounts_still_load() {
        let old: AgentSettings = serde_json::from_str(r#"{"claude_path": "/opt/claude"}"#)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(old.claude_path.as_deref(), Some("/opt/claude"));
        assert_eq!(old.all_accounts(), [Account::default_account()]);
        let session: crate::protocol::agents::SessionInfo =
            serde_json::from_value(serde_json::json!({
                "id": "s1", "project": "p1", "agent": "claude", "mode": "direct",
                "status": {"state": "stopped"}, "title": "t",
                "usage": {"input_tokens": 0, "output_tokens": 0, "cost_micro_usd": null}
            }))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(session.account, None);
    }
}
