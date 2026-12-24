const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const currentWindow = window.__TAURI__.window.getCurrentWindow();

/* French is the source text. en.js holds the English one, for every other language of Windows. */
const french = navigator.language.startsWith("fr");
const translate = (text) => (french ? text : ENGLISH[text] ?? text.replace(/^SMS au /, "Text "));
const t = (parts, ...values) => translate(parts.join("{}")).split("{}").map((part, i) => part + (values[i] ?? "")).join("");

function translatePage() {
  if (french) return;
  document.documentElement.lang = "en";
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const text = texts.currentNode.data.trim();
    if (text) texts.currentNode.data = texts.currentNode.data.replace(text, () => translate(text));
  }
  for (const name of ["aria-label", "placeholder"]) {
    for (const el of document.querySelectorAll(`[${name}]`)) el.setAttribute(name, translate(el.getAttribute(name)));
  }
}

const $ = (id) => document.getElementById(id);
const SCREENS = ["prepare", "account", "progress", "done"];

// Share of the whole bar taken by each step: [start, end].
const STEPS = {
  login: [t`Connexion à Apple`, 0, 10],
  certificate: [t`Certificat de signature`, 10, 20],
  sign: [t`Signature de l'app`, 20, 40],
  install: [t`Copie sur l'iPhone`, 40, 95],
  pairing: [t`Fichier de pairing`, 95, 100],
};

let screen = "prepare";
let ipa = null;
let devices = [];
let udid = null;
let pairing = false;
let signedIn = null;
let signingIn = null;

function show(name) {
  screen = name;
  document.body.dataset.screen = name;
  for (const el of document.querySelectorAll(".screen")) el.hidden = el.id !== name;
  const at = SCREENS.indexOf({ failed: "progress", options: "prepare" }[name] ?? name);
  document.querySelectorAll("#nav li").forEach((li, i) => {
    li.classList.toggle("on", i === at);
    li.classList.toggle("past", i < at);
    if (i === at) li.setAttribute("aria-current", "step");
    else li.removeAttribute("aria-current");
  });
}

function showError(id, text) {
  $(id).textContent = translate(text ?? "");
  $(id).hidden = !text;
}

function element(tag, className, text) {
  const el = document.createElement(tag);
  el.className = className;
  if (text) el.textContent = text;
  return el;
}

function fail(failure) {
  $("reason").textContent = translate(failure.reason);
  $("details").textContent = failure.details;
  show("failed");
}

/* Prepare */

const selected = () => devices.find((d) => d.udid === udid);

function setIpa(found, origin) {
  if (!found) return;
  ipa = found;
  loadOptions();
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
  $("ipa-detail").textContent = t`Téléchargement depuis GitHub…`;
  setDownload(0);
  showError("ipa-error");
  try {
    const found = await invoke("download_ipa");
    if (ipa === before) setIpa(found, t`Dernière version, téléchargée depuis GitHub`);
  } catch (e) {
    if (ipa !== before) return;
    const local = ipa ?? await invoke("find_ipa");
    $("download").hidden = true;
    $("reload").hidden = false;
    $("ipa-detail").textContent = t`Réessaie, ou choisis un fichier`;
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
    ? element("span", "state state--ok", device.wifi ? t`Prêt en Wi-Fi` : t`Prêt`)
    : element("span", "state state--wait", t`Touche « Se fier » sur l'appareil`);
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
  text.append(element("b", "", t`Branche ton iPhone`), element("span", "muted", t`Déverrouillé, avec un câble USB. Le Wi-Fi s'active ensuite, une fois.`));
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
    $("side-name").textContent = device?.name ?? t`Aucun`;
    $("side-state").textContent = !device ? t`Branche-le en USB` : device.trusted ? t`iOS ${device.version}, prêt` : t`En attente de confiance`;
  }
  renderReady();
}

function renderReady() {
  const trusted = Boolean(selected()?.trusted);
  $("to-options").disabled = !ipa;
  $("to-options").textContent = ipa && !same(options, freshOptions()) ? t`Réglages modifiés` : t`Réglages`;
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

/* Options of the chosen app */

// An absent key already means no.
const setFlag = (key, on) => setKey(key, on || (key in ipa.info ? false : undefined));
// [title, explanation, get, set, shown]. A plain key of Info.plist needs no set.
const SWITCHES = [
  [t`Fichiers visibles`, t`Les documents de l'app apparaissent dans l'app Fichiers.`, () => value("UIFileSharingEnabled") === true && value("LSSupportsOpeningDocumentsInPlace") === true, (on) => { setFlag("UIFileSharingEnabled", on); setFlag("LSSupportsOpeningDocumentsInPlace", on); }],
  [t`120 Hz`, t`Autorise la fréquence maximale des iPhone Pro.`, "CADisableMinimumFrameDurationOnPhone"],
  [t`Plein écran sur iPad`, t`Désactive le partage d'écran.`, "UIRequiresFullScreen"],
  [t`Connexions HTTP`, t`Autorise les sites sans chiffrement.`, () => value("NSAppTransportSecurity")?.NSAllowsArbitraryLoads === true, (on) => setKey("NSAppTransportSecurity", on ? { ...value("NSAppTransportSecurity"), NSAllowsArbitraryLoads: true } : without(value("NSAppTransportSecurity"), "NSAllowsArbitraryLoads"))],
  [t`Plus de mémoire`, t`Utile aux émulateurs et aux gros jeux. Apple peut le refuser à un compte gratuit.`, () => options.more_memory, (on) => { options.more_memory = on; }],
  [t`App Apple Watch`, t`Elle échoue souvent à l'installation avec un compte gratuit.`, () => options.keep_watch, (on) => { options.keep_watch = on; }, () => ipa.watch],
];
// Set by other fields, or the app would not start without them.
const HIDDEN_KEYS = ["CFBundleIdentifier", "CFBundleDisplayName", "CFBundleExecutable", "CFBundlePackageType", "CFBundleIcons", "CFBundleIcons~ipad", "UISupportedDevices"];
const ICON_SIZES = [120, 180, 152, 167];

let options = null;
const freshOptions = () => ({ name: "", bundle_id: "", icon: null, extensions: "keep", keep_watch: false, more_memory: false, info: {} });
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const value = (key) => (key in options.info ? options.info[key] : ipa.info[key]) ?? undefined;
const without = (object, key) => { const { [key]: _, ...rest } = object ?? {}; return Object.keys(rest).length ? rest : undefined; };

/* `undefined` removes the key. Going back to the app's own value forgets the change. */
function setKey(key, next) {
  if (same(next, ipa.info[key])) delete options.info[key];
  else options.info[key] = next ?? null;
}

function loadOptions() {
  options = freshOptions();
  try {
    Object.assign(options, JSON.parse(localStorage.getItem(ipa.bundle_id)));
  } catch { /* Nothing kept, or unreadable: the app's own settings are fine. */ }
}

function saveOptions() {
  try {
    if (same(options, freshOptions())) localStorage.removeItem(ipa.bundle_id);
    else localStorage.setItem(ipa.bundle_id, JSON.stringify(options));
  } catch { /* Storage full: the settings still apply to this installation. */ }
}

async function iconBitmap() {
  const bytes = Uint8Array.from(atob(options.icon), (c) => c.charCodeAt(0));
  return createImageBitmap(new Blob([bytes], { type: "image/png" }));
}

/* iOS wants square icons without transparency. */
function drawIcon(canvas, image) {
  const side = Math.min(image.width, image.height);
  const context = canvas.getContext("2d", { alpha: false });
  context.imageSmoothingQuality = "high";
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, canvas.width, canvas.height);
}

const pngOf = (canvas) => new Promise((done) => { canvas.toBlob(async (blob) => done(new Uint8Array(await blob.arrayBuffer())), "image/png"); });

async function pickIcon(file) {
  if (!file) return;
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 180;
    drawIcon(canvas, await createImageBitmap(file));
    options.icon = btoa(Array.from(await pngOf(canvas), (b) => String.fromCharCode(b)).join(""));
    showError("options-error");
  } catch {
    showError("options-error", t`Cette image est illisible`);
  }
  $("icon-file").value = "";
  changed();
}

/* What the program expects: the icon in each size, and nothing for the fields left as they were. */
async function optionsToSend() {
  const { icon, ...rest } = options;
  if (!icon) return rest;
  const image = await iconBitmap();
  const icons = [];
  for (const size of ICON_SIZES) {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = size;
    drawIcon(canvas, image);
    icons.push(Array.from(await pngOf(canvas)));
  }
  return { ...rest, icons };
}

function switchRow([title, text, get, set, shown]) {
  if (shown && !shown()) return [];
  const row = element("label", "switch");
  const box = element("input", "");
  box.type = "checkbox";
  box.checked = typeof get === "string" ? value(get) === true : get();
  box.onchange = () => {
    if (typeof get === "string") setFlag(get, box.checked);
    else set(box.checked);
    saveOptions();
    renderKeys();
  };
  const words = element("span", "row__text");
  words.append(element("b", "", title), element("span", "muted", text));
  row.append(words, box);
  return [row];
}

function keyRow(key) {
  const row = element("div", "key");
  const current = value(key);
  const edit = (next) => {
    setKey(key, next);
    row.classList.toggle("changed", key in options.info);
    saveOptions();
    renderFields();
  };
  let field;
  if (typeof current === "boolean") {
    field = element("input", "");
    field.type = "checkbox";
    field.checked = current;
    field.onchange = () => edit(field.checked);
  } else if (typeof current === "string") {
    field = element("input", "");
    field.value = current;
    field.onchange = () => edit(field.value);
  } else {
    field = element(typeof current === "object" ? "textarea" : "input", "");
    field.value = JSON.stringify(current, null, 2);
    field.onchange = () => {
      try {
        const next = JSON.parse(field.value);
        if (typeof next !== typeof current || next === null || Array.isArray(next) !== Array.isArray(current)) throw new Error();
        field.removeAttribute("aria-invalid");
        edit(next);
      } catch {
        field.setAttribute("aria-invalid", "true");
      }
    };
  }
  field.spellcheck = false;
  field.setAttribute("aria-label", key);
  const remove = element("button", "btn btn--ghost", "×");
  remove.type = "button";
  remove.setAttribute("aria-label", t`Supprimer ${key}`);
  remove.onclick = () => { setKey(key, undefined); changed(); };
  row.classList.toggle("changed", key in options.info);
  row.append(element("code", "", key), field, remove);
  return row;
}

function renderKeys() {
  const search = $("search").value.trim().toLowerCase();
  const keys = [...new Set([...Object.keys(options.info), ...Object.keys(ipa.info)])]
    .filter((key) => value(key) !== undefined && !HIDDEN_KEYS.includes(key) && key.toLowerCase().includes(search))
    .sort();
  $("keys").replaceChildren(...keys.map(keyRow));
}

/* Leaves alone the field being typed in. */
function fill(field, text) {
  if (field !== document.activeElement) field.value = text;
}

function renderFields() {
  $("options-title").textContent = t`Réglages de ${ipa.name}`;
  fill($("opt-name"), options.name || ipa.name);
  fill($("opt-id"), options.bundle_id || ipa.bundle_id);
  // The pairing and its own updates look for this exact ID.
  $("opt-id").disabled = ipa.ianvil;
  for (const field of document.querySelectorAll("#options [data-key]")) fill(field, value(field.dataset.key) ?? "");
  $("switches").replaceChildren(...SWITCHES.flatMap(switchRow));
  $("extensions").hidden = !ipa.extensions;
  $("extensions-text").textContent = t`Widgets, partage, clavier… Cette app en a ${ipa.extensions}. Chacune prend un App ID, et Apple en donne 10 par semaine à un compte gratuit.`;
  for (const radio of document.getElementsByName("extensions")) radio.checked = radio.value === options.extensions;
  $("icon-reset").hidden = !options.icon;
}

async function renderIcon() {
  const canvas = $("icon");
  canvas.getContext("2d", { alpha: false });
  if (options.icon) drawIcon(canvas, await iconBitmap());
  else {
    const context = canvas.getContext("2d");
    context.fillStyle = "#14151c";
    context.fillRect(0, 0, 180, 180);
    context.fillStyle = "#9a9eac";
    context.font = "600 72px Inter, sans-serif";
    context.textAlign = "center";
    context.textBaseline = "middle";
    context.fillText([...ipa.name][0]?.toUpperCase() ?? "", 90, 96);
  }
}

function changed() {
  saveOptions();
  renderFields();
  renderKeys();
  renderIcon();
}

function addKey() {
  const key = $("new-key").value.trim();
  if (!key || value(key) !== undefined || HIDDEN_KEYS.includes(key)) return $("new-key").focus();
  setKey(key, JSON.parse($("new-type").value));
  $("new-key").value = $("search").value = "";
  changed();
  [...$("keys").querySelectorAll("input, textarea")].find((f) => f.ariaLabel === key)?.focus();
}

/* Pairing alone */

function pairStatus(text, done = false) {
  $("pair-status").classList.toggle("ok", done);
  $("pair-status").textContent = text;
  $("pair-status").hidden = !text;
}

async function pairWith(command, done, doing = t`Pairing en cours, garde l'iPhone déverrouillé…`) {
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
    $("pairing-error").textContent = translate(e.reason);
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
  const credentials = signedIn ? null : { email: $("email").value.trim(), password: $("password").value };
  const email = signingIn = signedIn ?? credentials.email;
  $("password").value = "";
  document.querySelector('[data-step="pairing"]').hidden = !ipa.ianvil;
  $("keep").textContent = selected()?.wifi ? t`Garde l'iPhone déverrouillé, sur le même Wi-Fi.` : t`Garde l'iPhone branché et déverrouillé.`;
  setStep("login", 0);
  show("progress");
  try {
    const outcome = await invoke("install", { ipa: ipa.path, udid, options: await optionsToSend(), credentials });
    $("trust").textContent = email;
    $("pairing-error").hidden = $("pair-retry").hidden = !outcome.pairing_error;
    $("done-title").textContent = t`${options.name || ipa.name} est sur ton iPhone`;
    $("done-lead").textContent = ipa.ianvil ? t`Quatre réglages sur l'iPhone avant de l'ouvrir.` : t`À faire une seule fois sur l'iPhone. Avec un compte gratuit, réinstalle l'app avant 7 jours avec le même Apple ID : ses données restent.`;
    for (const li of document.querySelectorAll(".todo .ianvil")) li.hidden = !ipa.ianvil;
    show("done");
  } catch (e) {
    $("ask").close();
    fail(e);
  }
}

function openAccount() {
  $("credentials").hidden = $("credentials").disabled = Boolean(signedIn);
  $("signed-in").hidden = !signedIn;
  $("signed-email").textContent = signedIn ?? "";
  show("account");
  if (!signedIn) $("email").focus();
}

/* Questions */

const QUESTIONS = {
  code: (q) => (q.sent
    ? [t`Code de validation`, t`Tape les 6 chiffres qu'Apple vient d'envoyer.`]
    : [t`Code de validation`, t`Choisis où recevoir le code.`]),
  team: () => [t`Quelle équipe ?`, t`Ce compte appartient à plusieurs équipes de développement.`],
  revoke: () => [t`Trop de certificats`, t`Apple en limite le nombre. Choisis celui à révoquer : les apps signées avec lui ne s'ouvriront plus.`],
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
    const button = element("button", question.kind === "revoke" ? "choice danger" : "choice", translate(choice.label));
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
$("to-account").onclick = openAccount;
$("change-account").onclick = () => { signedIn = null; openAccount(); };
$("another").onclick = () => show("prepare");
$("to-options").onclick = () => { show("options"); changed(); };
$("options-done").onclick = () => { renderReady(); show("prepare"); };
$("options-reset").onclick = () => { options = freshOptions(); $("search").value = ""; showError("options-error"); changed(); };
$("opt-name").onchange = () => { const name = $("opt-name").value.trim(); options.name = name === ipa.name ? "" : name; changed(); };
$("opt-id").onchange = () => { const id = $("opt-id").value.trim(); options.bundle_id = id === ipa.bundle_id ? "" : id; changed(); };
for (const field of document.querySelectorAll("#options [data-key]")) field.onchange = () => { setKey(field.dataset.key, field.value.trim() || undefined); changed(); };
for (const radio of document.getElementsByName("extensions")) radio.onchange = () => { options.extensions = radio.value; saveOptions(); };
$("icon-file").onchange = () => pickIcon($("icon-file").files[0]);
$("icon-reset").onclick = () => { options.icon = null; changed(); };
$("search").oninput = renderKeys;
$("add-key").onclick = addKey;
$("new-key").onkeydown = (e) => { if (e.key === "Enter") addKey(); };
$("pair").onclick = () => pairWith("pair", t`Pairing en place. Ferme complètement Ianvil sur l'iPhone, puis rouvre-le.`);
$("export").onclick = () => pairWith("export_pairing", t`Fichier enregistré. Il donne accès à ton iPhone : ne le partage pas.`);
$("wifi").onclick = () => pairWith("enable_wifi", t`Wi-Fi activé. Débranche l'iPhone : il revient ici, déverrouillé et sur le même réseau que ce PC.`, t`Activation du Wi-Fi…`);
$("pair-retry").onclick = retryPairing;
$("back").onclick = () => show("prepare");
$("retry").onclick = () => show("prepare");
$("account").onsubmit = install;
$("copy").onclick = async () => {
  await navigator.clipboard.writeText($("details").textContent);
  $("copy").textContent = t`Copié`;
  setTimeout(() => ($("copy").textContent = t`Copier le rapport`), 1500);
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
listen("step", ({ payload: [step, percent] }) => {
  // Apple accepted the account: a later failure must not ask for it again.
  if (step !== "login") signedIn = signingIn;
  setStep(step, percent);
});
listen("ask", ({ payload }) => ask(payload));
listen("tauri://drag-enter", () => document.body.classList.toggle("dropping", screen === "prepare"));
listen("tauri://drag-leave", () => document.body.classList.remove("dropping"));
listen("tauri://drag-drop", ({ payload }) => {
  document.body.classList.remove("dropping");
  if (screen === "prepare" && payload.paths[0]) chooseIpa("open_ipa", { path: payload.paths[0] });
});

translatePage();
show("prepare");
downloadIpa();
renderDevices();
pollDevices();
