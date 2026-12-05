// A small table for .csv and .tsv files, an example of an Ovra extension
// screen (docs/specs/extensions.md, level 4). It talks to Ovra only through
// the bridge: ext_ready (its file, Ovra's theme, its settings), ext_changed
// (the file's whole new text) and ext_open (a web link the person confirms).

const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
const state = document.getElementById("state");
const sheet = document.getElementById("sheet");

/** Splits `text` into rows of fields: quotes may hold separators, quotes and line breaks. */
function parse(text, separator) {
  const rows = [];
  let row = [];
  let field = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"' && field === "") quoted = true;
    else if (c === separator) {
      row.push(field);
      field = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(field);
      rows.push(row);
      row = [];
      field = "";
    } else field += c;
  }
  if (field !== "" || row.length > 0) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}

function quote(field, separator) {
  return /["\r\n]/.test(field) || field.includes(separator) ? `"${field.replaceAll('"', '""')}"` : field;
}

function serialize(rows, separator, ending) {
  const text = rows.map((row) => row.map((field) => quote(field, separator)).join(separator)).join(ending);
  return rows.length > 0 ? text + ending : text;
}

/** A cell's text; a plain https link in it opens through Ovra after the person's press. */
function fill(cell, value) {
  cell.textContent = value;
  if (/^https:\/\/\S+$/.test(value)) {
    const link = document.createElement("a");
    link.href = value;
    link.textContent = value;
    link.addEventListener("click", (event) => {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) void invoke("ext_open", { link: value });
    });
    link.title = "Ctrl+click to open";
    cell.replaceChildren(link);
  }
}

function render(rows, onEdit) {
  const table = document.createElement("table");
  rows.forEach((row, r) => {
    const tr = document.createElement("tr");
    row.forEach((value, c) => {
      const cell = document.createElement(r === 0 ? "th" : "td");
      fill(cell, value);
      cell.contentEditable = "plaintext-only";
      cell.addEventListener("input", () => onEdit(r, c, cell.textContent ?? ""));
      cell.addEventListener("blur", () => fill(cell, rows[r][c]));
      tr.append(cell);
    });
    table.append(tr);
  });
  sheet.replaceChildren(table);
}

async function start() {
  const { file, theme } = await invoke("ext_ready");
  for (const [name, value] of Object.entries(theme)) document.documentElement.style.setProperty(name, value);
  const separator = file.path.toLowerCase().endsWith(".tsv") ? "\t" : ",";
  const ending = file.text.includes("\r\n") ? "\r\n" : "\n";
  const rows = parse(file.text, separator);
  state.textContent = rows.length === 0 ? "The file is empty." : "";
  render(rows, (r, c, value) => {
    rows[r][c] = value;
    void invoke("ext_changed", { text: serialize(rows, separator, ending) });
  });
}

start().catch((err) => {
  state.textContent = `Could not show the file: ${err}`;
});
