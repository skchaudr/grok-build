import { defineWorkflow } from "@osolmaz/pi-workflows";
import base from "/Users/sab-mini/repos/grok-build/.pi/workflows/plan-review.workflow.ts";
export default defineWorkflow({ ...(base as any), exits: { approved: { from: "approved" }, cancelled: { from: "cancelled" } } });
