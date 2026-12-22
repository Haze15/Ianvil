const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const currentWindow = window.__TAURI__.window.getCurrentWindow();

const $ = (id) => document.getElementById(id);
const SCREENS = ["prepare", "account", "progress", "done"];

// Share of the whole bar taken by each step: [start, end].
const STEPS = {
  login: ["Connexion à Apple", 0, 10],
  certificate: ["Certificat de signature", 10, 20],
  sign: ["Signature de l'app", 20, 40],
  install: ["Copie sur l'iPhone", 40, 95],
  pairing: ["Fichier de pairing", 95, 100],
};

let screen = "prepare";
let ipa = null;
let devices = [];
let udid = null;
let pairing = false;

function show(name) {
  screen = name;
  document.body.dataset.screen = name;
  for (const el of document.querySelectorAll(".screen")) el.hidden = el.id !== name;
  const at = SCREENS.indexOf(name === "failed" ? "progress" : name);
  document.querySelectorAll("#nav li").forEach((li, i) => {
    li.classList.toggle("on", i === at);
    li.classList.toggle("past", i < at);
    if (i === at) li.setAttribute("aria-current", "step");
    else li.removeAttribute("aria-current");
  });
}

function showError(id, text) {
  $(id).textContent = text ?? "";
  $(id).hidden = !text;
}

function element(tag, className, text) {
  const el = document.createElement(tag);
  el.className = className;
  if (text) el.textContent = text;
  return el;
}

function fail(failure) {
  $("reason").textContent = failure.reason;
  $("details").textContent = failure.details;
  show("failed");
}

/* Prepare */

const selected = () => devices.find((d) => d.udid === udid);

function setIpa(found, origin) {
  if (!found) return;
  ipa = found;
  $("ipa-name").textContent = `${ipa.name} ${ipa.version}`;
  $("ipa-detail").textContent = origin ?? ipa.path;
  $("ipa-detail").title = ipa.path;
  $("download").hidden = true;
  $("reload").hidden = Boolean(origin);
  $("pick").closest(".row").classList.add("ready");
  showError("ipa-error");
  renderReady();
}

function setDownload(percent) {
  $("download").firstElementChild.style.width = `${percent}%`;
  $("download").setAttribute("aria-valuenow", percent);
}

/* Latest version from the repository. A file the user picks meanwhile wins. */
async function downloadIpa() {
  const before = ipa;
  $("reload").hidden = true;
  $("download").hidden = false;
  $("ipa-detail").textContent = "Téléchargement depuis GitHub…";
  setDownload(0);
  showError("ipa-error");
  try {
    const found = await invoke("download_ipa");
    if (ipa === before) setIpa(found, "Dernière version, téléchargée depuis GitHub");
  } catch (e) {
    if (ipa !== before) return;
    const local = ipa ?? await invoke("find_ipa");
    $("download").hidden = true;
    $("reload").hidden = false;
    $("ipa-detail").textContent = "Réessaie, ou choisis un fichier";
    setIpa(local);
    showError("ipa-error", e.reason);
  }
}

async function chooseIpa(command, args) {
  try {
    setIpa(await invoke(command, args));
  } catch (e) {
    showError("ipa-error", e.reason);
  }
}

function deviceRow(device) {
  const row = element("button", "row");
  row.type = "button";
  row.setAttribute("aria-pressed", device.udid === udid);
  row.classList.toggle("ready", device.trusted);
  const tile = element("span", "tile");
  tile.innerHTML = '<svg viewBox="0 0 24 24"><rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/></svg>';
  const text = element("span", "row__text");
  text.append(element("b", "", device.name), element("span", "muted", `iOS ${device.version}`));
  const state = device.trusted
    ? element("span", "state state--ok", device.wifi ? "Prêt en Wi-Fi" : "Prêt")
    : element("span", "state state--wait", "Touche « Se fier » sur l'appareil");
  row.append(tile, text, state);
  row.onclick = () => {
    udid = device.udid;
    renderDevices();
  };
  return row;
}

function emptyRow() {
  const row = element("div", "row");
  const tile = element("span", "tile");
  tile.innerHTML = '<svg viewBox="0 0 24 24"><path d="M9 3v5M15 3v5M6.5 8h11v3a5.5 5.5 0 0 1-11 0zM12 16.5V21"/></svg>';
  const text = element("span", "row__text");
  text.append(element("b", "", "Branche ton iPhone"), element("span", "muted", "Déverrouillé, avec un câble USB. Le Wi-Fi s'active ensuite, une fois."));
  row.append(tile, text);
  return row;
}

let drawn = "";
function renderDevices() {
  if (!selected()) udid = devices[0]?.udid ?? null;
  // Redrawing on every poll would drop the keyboard focus.
  const state = JSON.stringify([devices, udid]);
  if (state !== drawn) {
    drawn = state;
    $("devices").replaceChildren(...(devices.length ? devices.map(deviceRow) : [emptyRow()]));
    const device = selected();
    if (device?.wifi) pairStatus("");
    $("side-name").textContent = device?.name ?? "Aucun";
    $("side-state").textContent = !device ? "Branche-le en USB" : device.trusted ? `iOS ${device.version}, prêt` : "En attente de confiance";
  }
  renderReady();
}

function renderReady() {
  const trusted = Boolean(selected()?.trusted);
  $("to-account").disabled = !(ipa && trusted) || pairing;
  $("pair").disabled = $("export").disabled = $("wifi").disabled = !trusted || pairing;
  $("wifi").hidden = Boolean(selected()?.wifi);
}

async function pollDevices() {
  if (screen === "prepare") {
    try {
      devices = await invoke("devices");
      showError("device-error");
    } catch (e) {
      devices = [];
      showError("device-error", e.reason);
    }
    renderDevices();
  }
  setTimeout(pollDevices, 1500);
}

/* Pairing alone */

function pairStatus(text, done = false) {
  $("pair-status").classList.toggle("ok", done);
  $("pair-status").textContent = text;
  $("pair-status").hidden = !text;
}

async function pairWith(command, done, doing = "Pairing en cours, garde l'iPhone déverrouillé…") {
  pairing = true;
  renderReady();
  pairStatus(doing);
  try {
    const result = await invoke(command, { udid });
    pairStatus(result === false ? "" : done, true);
  } catch (e) {
    pairStatus("");
    fail(e);
  }
  pairing = false;
  renderReady();
}

async function retryPairing() {
  $("pair-retry").disabled = true;
  try {
    await invoke("pair", { udid });
    $("pairing-error").hidden = $("pair-retry").hidden = true;
  } catch (e) {
    $("pairing-error").textContent = e.reason;
  }
  $("pair-retry").disabled = false;
}

/* Install */

function setStep(step, percent) {
  const [label, from, to] = STEPS[step];
  const total = Math.round(from + ((to - from) * percent) / 100);
  $("stage").textContent = label;
  $("percent").textContent = total;
  $("fill").style.width = `${total}%`;
  $("bar").setAttribute("aria-valuenow", total);
  const at = Object.keys(STEPS).indexOf(step);
  document.querySelectorAll("#steps li").forEach((li, i) => {
    li.classList.toggle("on", i === at);
    li.classList.toggle("past", i < at);
  });
}

async function install(event) {
  event.preventDefault();
  const email = $("email").value.trim();
  const password = $("password").value;
  $("password").value = "";
  $("keep").textContent = selected()?.wifi ? "Garde l'iPhone déverrouillé, sur le même Wi-Fi." : "Garde l'iPhone branché et déverrouillé.";
  setStep("login", 0);
  show("progress");
  try {
    const outcome = await invoke("install", { ipa: ipa.path, udid, email, password });
    $("trust").textContent = email;
    $("pairing-error").hidden = $("pair-retry").hidden = !outcome.pairing_error;
    show("done");
  } catch (e) {
    $("ask").close();
    fail(e);
  }
}

/* Questions */

const QUESTIONS = {
  code: (q) => (q.sent
    ? ["Code de validation", "Tape les 6 chiffres qu'Apple vient d'envoyer."]
    : ["Code de validation", "Choisis où recevoir le code."]),
  team: () => ["Quelle équipe ?", "Ce compte appartient à plusieurs équipes de développement."],
  revoke: () => ["Trop de certificats", "Apple en limite le nombre. Choisis celui à révoquer : les apps signées avec lui ne s'ouvriront plus."],
};

function reply(value) {
  $("ask").close();
  invoke("answer", { value });
}

function ask(question) {
  const [title, text] = QUESTIONS[question.kind](question);
  $("ask-title").textContent = title;
  $("ask-text").textContent = text;
  showError("ask-error", question.error);
  $("code").hidden = !question.sent;
  $("code").value = "";
  $("choices").replaceChildren(...question.choices.map((choice) => {
    const button = element("button", question.kind === "revoke" ? "choice danger" : "choice", choice.label);
    button.type = "button";
    if (choice.detail) button.append(element("span", "muted", choice.detail));
    button.onclick = () => reply(choice.value);
    return button;
  }));
  if (!$("ask").open) $("ask").showModal();
  if (question.sent) $("code").focus();
  // Enter must never revoke a certificate by accident.
  else if (question.kind === "revoke") $("ask-cancel").focus();
}

/* Wiring */

$("minimize").onclick = () => currentWindow.minimize();
$("close").onclick = $("finish").onclick = () => currentWindow.close();
$("pick").onclick = () => chooseIpa("pick_ipa");
$("reload").onclick = downloadIpa;
$("to-account").onclick = () => { show("account"); $("email").focus(); };
$("pair").onclick = () => pairWith("pair", "Pairing en place. Ferme complètement Ianvil sur l'iPhone, puis rouvre-le.");
$("export").onclick = () => pairWith("export_pairing", "Fichier enregistré. Il donne accès à ton iPhone : ne le partage pas.");
$("wifi").onclick = () => pairWith("enable_wifi", "Wi-Fi activé. Débranche l'iPhone : il revient ici, déverrouillé et sur le même réseau que ce PC.", "Activation du Wi-Fi…");
$("pair-retry").onclick = retryPairing;
$("back").onclick = () => show("prepare");
$("retry").onclick = () => show("prepare");
$("account").onsubmit = install;
$("copy").onclick = async () => {
  await navigator.clipboard.writeText($("details").textContent);
  $("copy").textContent = "Copié";
  setTimeout(() => ($("copy").textContent = "Copier le rapport"), 1500);
};
$("ask-cancel").onclick = () => reply(null);
// Escape must answer too, or the installation would wait forever.
$("ask").oncancel = (e) => { e.preventDefault(); reply(null); };
$("ask").firstElementChild.onsubmit = (e) => e.preventDefault();
$("code").oninput = () => {
  $("code").value = $("code").value.replace(/\D/g, "");
  if ($("code").value.length === 6) reply($("code").value);
};

listen("download", ({ payload }) => setDownload(payload));
listen("step", ({ payload: [step, percent] }) => setStep(step, percent));
listen("ask", ({ payload }) => ask(payload));
listen("tauri://drag-enter", () => document.body.classList.toggle("dropping", screen === "prepare"));
listen("tauri://drag-leave", () => document.body.classList.remove("dropping"));
listen("tauri://drag-drop", ({ payload }) => {
  document.body.classList.remove("dropping");
  if (screen === "prepare" && payload.paths[0]) chooseIpa("open_ipa", { path: payload.paths[0] });
});

show("prepare");
downloadIpa();
renderDevices();
pollDevices();
