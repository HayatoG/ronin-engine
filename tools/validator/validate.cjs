const fs = require("node:fs");
const path = require("node:path");
const validator = require("gltf-validator");

async function main(files) {
  if (!files.length) throw new Error("Provide GLB paths. Prefix invalid cases with !.");
  const reports = [];
  for (const argument of files) {
    const invalid = argument.startsWith("!");
    const file = invalid ? argument.slice(1) : argument;
    const report = await validator.validateBytes(fs.readFileSync(file), {
      uri: path.basename(file), format: "glb", maxIssues: 100
    });
    const {numErrors, numWarnings, messages} = report.issues;
    const ok = invalid ? numErrors > 0 : numErrors === 0 && numWarnings === 0;
    reports.push({file: path.basename(file), invalid, ok, numErrors, numWarnings, messages});
    if (!ok) process.exitCode = 4;
  }
  console.log(JSON.stringify({validator: validator.version(), reports}, null, 2));
}
main(process.argv.slice(2)).catch(e => { console.error(e); process.exitCode = 6; });
