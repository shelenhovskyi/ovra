// Ovra runs this with the events as one JSON list on stdin
// (docs/specs/extensions.md, "Background extensions"). HOME is the
// extension's own data folder, the only one it may write.
const { appendFileSync, readFileSync } = require("node:fs");
const { join } = require("node:path");

const events = JSON.parse(readFileSync(0, "utf8"));
const lines = events.map((e) => `${new Date().toISOString()} ${JSON.stringify(e)}\n`);
appendFileSync(join(process.env.HOME, "events.log"), lines.join(""));
