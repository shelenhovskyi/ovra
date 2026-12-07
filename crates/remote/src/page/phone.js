// The certificate page (plain HTTP, docs/specs/companion.md section 4). It
// asks Ovra over HTTPS every two seconds: once that answers, this phone
// trusts the certificate and the computer shows the pairing code. It holds
// no secret, so nothing here is worth changing on the way.
const apple = /iPhone|iPad/.test(navigator.userAgent);
document.getElementById(apple ? "iphone" : "other").hidden = false;
const check = `https://${location.host}/api/trusted`;
async function ask() {
  try {
    await fetch(check, { mode: "no-cors", cache: "no-store" });
  } catch {
    setTimeout(ask, 2000);
    return;
  }
  document.getElementById("steps").hidden = true;
  document.getElementById("done").hidden = false;
}
ask();
