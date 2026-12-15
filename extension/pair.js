const codeView = document.getElementById("code");
const status = document.getElementById("status");
const retry = document.getElementById("retry");

function newCode() {
  const digits = crypto.getRandomValues(new Uint32Array(1))[0] % 1_000_000;
  const text = String(digits).padStart(6, "0");
  return `${text.slice(0, 3)} ${text.slice(3)}`;
}

async function start() {
  retry.hidden = true;
  const code = newCode();
  codeView.textContent = code;
  status.className = "status mute";
  status.textContent = "Keycove'da onay bekleniyor…";
  const reply = await chrome.runtime.sendMessage({ op: "pair", code });
  if (reply?.ok) {
    status.className = "status ok";
    status.textContent = "Bağlandı ✓ Bu pencere kapanıyor.";
    setTimeout(() => window.close(), 1500);
    return;
  }
  status.className = "status bad";
  const messages = {
    locked: "Önce Keycove'un kilidini aç.",
    denied: "Eşleştirme reddedildi.",
    timeout: "Süre doldu.",
    not_running: "Keycove çalışmıyor.",
    no_host: "Keycove bu bilgisayarda bulunamadı.",
  };
  // Keycove says why it refused (rejected, or nobody answered in time).
  const told = reply?.error === "denied" && reply?.message ? `${reply.message}.` : "";
  status.textContent = told || messages[reply?.error] || reply?.message || "Bağlanılamadı.";
  retry.hidden = false;
}

retry.addEventListener("click", start);
start();
