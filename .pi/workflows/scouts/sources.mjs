import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";

const pager = "crates/codegen/xai-grok-pager/";
const rust = [
  "src/views/acpx_modal.rs",
  "src/views/acpx_modal/run.rs",
  "src/views/acpx_modal/detail.rs",
  "src/app/modals.rs",
  "src/piw/gate.rs",
  "src/piw/client.rs",
  "src/piw/mirror.rs",
  "src/acpx/bundle.rs",
  "src/views/traces_modal/control.rs",
  "Cargo.toml",
];
export const paths = {
  ...Object.fromEntries(rust.map((file) => [file, pager + file])),
  "server/types.ts": "../pi-workflows/src/workflows/types.ts",
  "viewer/mod.rs": "../pi-workflows/tui/src/ui/mod.rs",
  "aa/plan.ts": "../aa-cli/workflows/feature-plan-selectable.workflow.ts",
  "aa/base.ts": "../aa-cli/workflows/base-slice.workflow.ts",
};
export const digest = (data) => createHash("sha256").update(data).digest("hex");
export function snapshot() {
  const files = Object.fromEntries(
    Object.entries(paths).map(([key, file]) => [key, readFileSync(file, "utf8")]),
  );
  const hash = digest(JSON.stringify(files));
  return { files, hash };
}
