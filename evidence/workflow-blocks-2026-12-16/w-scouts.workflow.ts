import { defineWorkflow } from "@osolmaz/pi-workflows";
import base from "/Users/sab-mini/repos/grok-build/.pi/workflows/scouts.workflow.ts";
// Wrapper: adds a named exit without editing the child file.
export default defineWorkflow({ ...(base as any), exits: { done: { from: "summary" } } });
