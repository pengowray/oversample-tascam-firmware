// Applies a patch made by tools/make_patch_data.py to TASCAM's V2.03 update file, in the browser.
// The file is checked by SHA-256 before and after; nothing is uploaded.
"use strict";

const $ = (id) => document.getElementById(id);
/* The two update files the page can make: "bat" (the default) and "fix", TASCAM's firmware with
   only the Bluetooth freeze fix. Each is loaded when first chosen. */
const patches = {};
let kind = "bat";
/* latest.json's "untested" says the bat build has not run on an X8 yet; "earlier" then names the
   last build that has, which "?earlier" in the address asks for. */
const wantsEarlier = new URLSearchParams(location.search).has("earlier");
let lastFile = null;
/* Counts the files made, so that a result for an earlier choice is dropped. */
let runs = 0;

/** What the X8's update screen and this page call the build. */
function buildName(which, manifest) {
  return which === "bat" ? `B${manifest.build}` : `${manifest.build}`;
}

async function loadPatch(which) {
  if (!patches[which]) {
    const latest = await (await fetch("patches/latest.json")).json();
    const earlier = which === "bat" && wantsEarlier && latest.earlier ? latest.earlier : null;
    const test = which === "bat" && !earlier && latest.untested === true;
    const folder = `patches/${which === "bat" ? (earlier || latest).folder : latest.fix.folder}/`;
    const manifest = await (await fetch(folder + "manifest.json")).json();
    const changes = new Uint8Array(await (await fetch(folder + "changes.bin")).arrayBuffer());
    patches[which] = { manifest, changes, name: buildName(which, manifest), test };
    if (which === "bat") {
      $("bat-build").textContent = `Build B${manifest.build}.`;
      /* A link to the earlier build, from the page of a build that has not run on an X8. */
      /* What an untested build adds over the earlier one, for its note. */
      $("test-adds").textContent = test && latest.adds ? latest.adds : "";
      patches[which].offersEarlier = Boolean(test && latest.earlier);
      if (patches[which].offersEarlier) {
        for (const name of document.querySelectorAll(".earlier-build")) name.textContent = `B${latest.earlier.build}`;
      }
    }
  }
  return patches[which];
}

/** Shows the chosen kind's note and table, and makes its file again if TASCAM's file is already here. */
async function choose(which) {
  kind = which;
  $("note-bat").hidden = which !== "bat";
  $("note-fix").hidden = which !== "fix";
  $("checks").replaceChildren();
  $("download").hidden = true;
  const chosen = await loadPatch(which);
  if (kind !== which) return;
  $("note-bat").hidden = which !== "bat" || chosen.test;
  $("note-test").hidden = which !== "bat" || !chosen.test;
  $("earlier-link").hidden = which !== "bat" || !chosen.offersEarlier;
  for (const item of document.querySelectorAll(".test-only")) item.hidden = which !== "bat" || !chosen.test;
  const { manifest } = chosen;
  $("build").textContent = chosen.name;
  $("original-name").textContent = `${manifest.original.name} (V2.03 build 217), ${manifest.original.size.toLocaleString()} bytes`;
  $("original-sha").textContent = manifest.original.sha256;
  $("patched-name").textContent = `${manifest.patched.name}, ${manifest.patched.size.toLocaleString()} bytes`;
  $("patched-sha").textContent = manifest.patched.sha256;
  if (lastFile) await handle(lastFile);
}

async function sha256(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** The .203 file inside a zip, by reading the zip's central directory. */
async function fromZip(zip) {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
  let end = zip.length - 22;
  while (end >= 0 && view.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw new Error("This zip file could not be read.");
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  for (let i = 0; i < count; i++) {
    const method = view.getUint16(at + 10, true);
    const compressed = view.getUint32(at + 20, true);
    const nameLength = view.getUint16(at + 28, true);
    const extra = view.getUint16(at + 30, true);
    const comment = view.getUint16(at + 32, true);
    const local = view.getUint32(at + 42, true);
    const name = new TextDecoder().decode(zip.subarray(at + 46, at + 46 + nameLength));
    at += 46 + nameLength + extra + comment;
    if (!name.toLowerCase().endsWith(".203")) continue;
    const dataAt = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    const data = zip.subarray(dataAt, dataAt + compressed);
    if (method === 0) return { name, bytes: data };
    if (method !== 8) throw new Error(`The zip uses a compression method this page can't read (${method}).`);
    const stream = new Blob([data]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    return { name, bytes: new Uint8Array(await new Response(stream).arrayBuffer()) };
  }
  throw new Error("The zip has no .203 update file in it.");
}

/** The patched file: the original with each run of changed bytes written over it. */
function applyPatch(original, { manifest, changes }) {
  const out = new Uint8Array(manifest.patched.size);
  out.set(original.subarray(0, Math.min(original.length, out.length)));
  const view = new DataView(changes.buffer, changes.byteOffset, changes.byteLength);
  for (let at = 0; at < changes.length; ) {
    const offset = view.getUint32(at, true);
    const length = view.getUint32(at + 4, true);
    out.set(changes.subarray(at + 8, at + 8 + length), offset);
    at += 8 + length;
  }
  return out;
}

function check(label, ok, detail) {
  const item = document.createElement("li");
  item.className = ok ? "ok" : "fail";
  item.innerHTML = '<span class="label"></span><span class="detail"></span>';
  item.querySelector(".label").textContent = label;
  item.querySelector(".detail").textContent = detail;
  $("checks").append(item);
  return ok;
}

async function handle(file) {
  $("checks").replaceChildren();
  const link = $("download");
  link.hidden = true;
  if (link.href) URL.revokeObjectURL(link.href);
  lastFile = file;
  const run = ++runs;
  try {
    const made = await loadPatch(kind);
    const { manifest } = made;
    let bytes = new Uint8Array(await file.arrayBuffer());
    let name = file.name;
    if (bytes[0] === 0x50 && bytes[1] === 0x4b) ({ name, bytes } = await fromZip(bytes));
    const before = await sha256(bytes);
    if (run !== runs) return;
    const isOriginal = before === manifest.original.sha256;
    if (!check("TASCAM V2.03 build 217", isOriginal,
        isOriginal ? `${name}: SHA-256 matches.`
          : `${name} is not TASCAM's ${manifest.original.name}: its SHA-256 is ${before}. Download V2.03 again from TASCAM.`)) return;
    const patched = applyPatch(bytes, made);
    const after = await sha256(patched);
    if (run !== runs) return;
    const isExpected = after === manifest.patched.sha256;
    if (!check(`Patched file, build ${made.name}`, isExpected,
        isExpected ? `${manifest.patched.name}: SHA-256 matches the published build.`
          : `The result's SHA-256 is ${after}, not the published one. Don't install it; please report this.`)) return;
    link.href = URL.createObjectURL(new Blob([patched], { type: "application/octet-stream" }));
    link.download = manifest.patched.name;
    link.textContent = `Save ${manifest.patched.name}`;
    link.hidden = false;
  } catch (error) {
    if (run === runs) check("Reading the file", false, error.message);
  }
}

$("file").addEventListener("change", (e) => e.target.files[0] && handle(e.target.files[0]));
const drop = $("drop");
drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("over"); });
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  drop.classList.remove("over");
  if (e.dataTransfer.files[0]) handle(e.dataTransfer.files[0]);
});
const failed = (error) => { $("build").textContent = `Could not load the patch: ${error.message}`; };
document.querySelectorAll('input[name="kind"]').forEach((input) => {
  input.addEventListener("change", () => input.checked && choose(input.value).catch(failed));
});
/* A reload can keep the last radio button checked; the page always starts on the bat detector. */
document.querySelector('input[name="kind"][value="bat"]').checked = true;
choose("bat").catch(failed);
