import { defineWorkflow } from "@osolmaz/pi-workflows";
import base from "/Users/sab-mini/repos/grok-build/.pi/workflows/build-slice.workflow.ts";
export default defineWorkflow({ ...(base as any), exits: { built: { from: "build" } } });
