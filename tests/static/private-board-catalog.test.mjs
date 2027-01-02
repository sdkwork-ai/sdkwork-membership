import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";

const root = path.resolve(import.meta.dirname, "../..");
const seedFiles = [
  "database/seeds/common/001_catalog.sql",
  "database/seeds/common/002_team_catalog.sql",
  "database/seeds/common/003_angel_catalog.sql",
];

function readSeed(relativePath) {
  return readFileSync(path.join(root, relativePath), "utf8").replace(/\r\n/g, "\n");
}

/** Split a single SQL tuple field list, respecting quoted strings. */
function splitFields(raw) {
  const fields = [];
  let current = "";
  let inQuote = false;
  for (let index = 0; index < raw.length; index += 1) {
    const character = raw[index];
    if (inQuote) {
      current += character;
      if (character === "'") {
        if (raw[index + 1] === "'") {
          current += "'";
          index += 1;
        } else {
          inQuote = false;
        }
      }
      continue;
    }
    if (character === "'") {
      inQuote = true;
      current += character;
    } else if (character === ",") {
      fields.push(current.trim());
      current = "";
    } else {
      current += character;
    }
  }
  fields.push(current.trim());
  return fields;
}

function tupleFields(line) {
  const start = line.indexOf("(");
  const end = line.lastIndexOf(")");
  if (start < 0 || end <= start) return [];
  return splitFields(line.slice(start + 1, end));
}

function unquote(field) {
  return field.startsWith("'") && field.endsWith("'")
    ? field.slice(1, -1).replaceAll("''", "'")
    : field;
}

function planRows() {
  const rows = [];
  for (const file of seedFiles) {
    const sql = readSeed(file);
    const blocks = sql.matchAll(/INSERT INTO membership_plan \(([\s\S]*?)\) VALUES\s*([\s\S]*?)\nON CONFLICT/g);
    for (const block of blocks) {
      for (const line of block[2].split("\n")) {
        if (!/^\s*\('plan-/.test(line)) continue;
        const fields = tupleFields(line);
        const rank = fields.slice(6).find((field) => /^\d+$/.test(field));
        assert.ok(rank, `plan row without numeric rank: ${line}`);
        rows.push({ id: unquote(fields[0]), rank: Number(rank), file });
      }
    }
  }
  return rows;
}

function boardBenefitRows() {
  const rows = [];
  const sql = readSeed("database/seeds/common/003_angel_catalog.sql");
  for (const line of sql.split("\n")) {
    if (!line.startsWith("  ('plan-board") || !line.includes("-benefit-")) continue;
    const fields = tupleFields(line);
    rows.push({
      planId: unquote(fields[3]),
      benefitId: unquote(fields[5]),
      benefitCode: unquote(fields[6]),
      rowId: unquote(fields[0]),
    });
  }
  return rows;
}

test("private board plan ranks do not collide with other membership audiences", () => {
  const plans = planRows();
  const boardPlans = plans.filter((plan) => plan.id.startsWith("plan-board"));
  const otherRanks = new Set(plans.filter((plan) => !plan.id.startsWith("plan-board")).map((plan) => plan.rank));
  const boardRanks = new Set(boardPlans.map((plan) => plan.rank));
  assert.equal(boardPlans.length, 3);
  assert.equal(boardRanks.size, 3, "private board ranks must be distinct");
  for (const plan of boardPlans) {
    assert.ok(!otherRanks.has(plan.rank), `board rank ${plan.rank} collides with another audience (${plan.id})`);
  }
});

test("private board plan benefits stay inside the board entitlement family", () => {
  const benefits = boardBenefitRows();
  assert.equal(benefits.length, 28);
  for (const benefit of benefits) {
    assert.ok(benefit.benefitCode.startsWith("private_board_"), `${benefit.rowId} binds non-board benefit ${benefit.benefitCode}`);
    assert.ok(!benefit.benefitCode.includes("angel_"), `${benefit.rowId} binds an angel benefit`);
  }
  const essentialCodes = new Set(benefits.filter((b) => b.planId === "plan-board-essential").map((b) => b.benefitCode));
  const visionCodes = new Set(benefits.filter((b) => b.planId === "plan-board-vision").map((b) => b.benefitCode));
  assert.ok(essentialCodes.has("private_board_peer_group"), "Essential must include the online peer group");
  assert.ok(!visionCodes.has("private_board_brand_feature"), "Vision must not carry the non-core brand-content benefit");
});
