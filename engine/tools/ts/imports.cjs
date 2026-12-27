// Run from the private staging directory. Parse syntax without resolving
// dependencies through Node or evaluating any user-provided code.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const ts = require(process.argv[2]);
const files = new Set(JSON.parse(fs.readFileSync("sources.json", "utf8")));

function reject(file, node, reason) {
  const pos = file.getLineAndCharacterOfPosition(node.getStart(file));
  process.stderr.write(file.fileName + ":" + (pos.line + 1) + ":" +
    (pos.character + 1) + ": E_IMPORT: " + reason + "\n");
  process.exit(1);
}

function validate(file, literal) {
  if (!ts.isStringLiteral(literal)) reject(file, literal, "literal specifier required");
  const spec = literal.text;
  if (spec === "@ronin/sdk" && file.fileName !== "sdk.ts") return;
  if (file.fileName === "sdk.ts" || !/^\.{1,2}\//.test(spec) ||
      /[\\:?#%\x00-\x1f]/.test(spec)) {
    reject(file, literal, "only local TypeScript modules and @ronin/sdk are available");
  }
  const parts = file.fileName.split("/");
  parts.pop();
  for (const part of spec.split("/")) {
    if (part === ".") continue;
    if (part === "..") {
      if (parts.length === 1) reject(file, literal, "outside src/");
      parts.pop();
    } else {
      if (part === "" || part === "node_modules") reject(file, literal, "invalid component");
      parts.push(part);
    }
  }
  const base = parts.join("/");
  const candidates = base.endsWith(".ts") ? [base] : [base + ".ts", base + "/index.ts"];
  if (candidates.filter(p => files.has(p)).length !== 1)
    reject(file, literal, "missing or ambiguous TypeScript module");
}

for (const name of files) {
  const text = fs.readFileSync(name, "utf8");
  const file = ts.createSourceFile(name, text, ts.ScriptTarget.ES2020, true, ts.ScriptKind.TS);
  if (file.hasNoDefaultLib || file.referencedFiles.length ||
      file.typeReferenceDirectives.length || file.libReferenceDirectives.length)
    reject(file, file, "reference directives are disabled");
  if (file.pragmas.has("ts-nocheck") || file.commentDirectives?.length)
    reject(file, file, "diagnostic suppression is disabled");
  function visit(node) {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      if (node.attributes) reject(file, node, "import attributes are disabled");
      if (node.moduleSpecifier) validate(file, node.moduleSpecifier);
    } else if (ts.isImportTypeNode(node)) {
      if (!ts.isLiteralTypeNode(node.argument)) reject(file, node, "invalid import type");
      validate(file, node.argument.literal);
    } else if (ts.isImportEqualsDeclaration(node) ||
               ts.isExternalModuleReference(node) ||
               (ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name)) ||
               node.kind === ts.SyntaxKind.ImportKeyword ||
               (ts.isMetaProperty(node) && node.keywordToken === ts.SyntaxKind.ImportKeyword) ||
               (ts.isIdentifier(node) && node.text === "require")) {
      reject(file, node, "use static imports only");
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
}
