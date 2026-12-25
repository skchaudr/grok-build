// @workflow-input area text Optional preset area: all (1-10), decisions (5-6), comparison (7), or workbench (1-4, 8-10).
// @workflow-input id integer Optional single slice ID (1-10) if not running an area.
// Option B pipeline: scout-slice -> build-slice -> stage -> integrate-slices -> install-sync.
// No scout gate and no Mini verify loop.
import { constants, copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import {
  action,
  compute,
  defineWorkflow,
  idempotentEffect,
  includeWorkflow,
  manualEffect,
  shell,
} from "@osolmaz/pi-workflows";
import { slices } from "./lib/briefs.mjs";
import { relativeFile } from "./lib/build-part.mjs";
import integrateSlices from "./integrate-slices.workflow.ts";
import { workbench } from "./lib/workbench.mjs";
import buildSlice from "./build-slice.workflow.ts";
import scoutSlice from "./scout-slice.workflow.ts";

const AREAS: Record<string, number[]> = {
  decisions: [5, 6],
  comparison: [7],
  workbench: [1, 2, 3, 4, 8, 9, 10],
};

const ALL_SLICES = [...slices, ...workbench];
const ALL_IDS = [...AREAS.decisions, ...AREAS.comparison, ...AREAS.workbench];
const NOTICE_BYTES = 140_061;

type Input = { area?: string; id?: number };
type Out = Record<string, any>;

function parseInput(value: unknown): Input {
  const v = (value ?? {}) as Record<string, unknown>;
  const hasArea = v.area !== undefined && v.area !== "";
  const hasId = v.id !== undefined && v.id !== "";
  if (hasArea === hasId) {
    throw Error("Provide either area (decisions, comparison, workbench) or a numeric slice id, not both.");
  }
  if (hasArea) {
    if (typeof v.area !== "string" || (v.area !== "all" && !Object.hasOwn(AREAS, v.area))) {
      throw Error("area must be all, decisions, comparison, or workbench.");
    }
    return { area: v.area };
  }
  const id = typeof v.id === "string" ? Number(v.id) : v.id;
  if (!Number.isInteger(id) || !ALL_SLICES.some((s) => s.id === id)) {
    throw Error("id must be a defined slice number (1-10).");
  }
  return { id: id as number };
}

function sliceById(id: number) {
  const slice = ALL_SLICES.find((s) => s.id === id);
  if (!slice) throw Error(`Unknown slice id: ${id}`);
  return slice;
}

export default defineWorkflow<Input>({
  source: import.meta.url,
  name: "run-slices-recovery",
  title: ({ input }) => {
    const parsed = parseInput(input);
    return parsed.area ? `Slices · ${parsed.area}` : `Slice · ${parsed.id}`;
  },
  input: parseInput,
  startAt: "prepare",
  maxSteps: 100,
  includes: {
    scout: includeWorkflow(scoutSlice as any, {
      input: ({ outputs }: any) => ({ id: outputs.next.id }),
    }),
    build: includeWorkflow(buildSlice as any, {
      input: ({ outputs }: any) => ({
        run: outputs.check_packet.run,
        digest: outputs.check_packet.digest,
      }),
    }),
    integrate: includeWorkflow(integrateSlices as any, {
      input: ({ outputs }: any) => {
        const { sliceIds } = outputs.prepare;
        const currentArea = (outputs.next_integrate as Out).area as string | undefined;
        const completed = (outputs.next as Out).completed as Out[];
        const targetIds = currentArea ? AREAS[currentArea] : sliceIds;
        const relevant = completed.filter((s) => targetIds.includes(s.id));
        const generated = relevant
          .filter((s) => s.existed)
          .map((s) => ({ target: s.suggested, codePath: s.codePath }));
        const scoutFindings = relevant.map((s) => ({
          id: s.id,
          references: s.references ?? [],
          reason: s.reason ?? "",
          ...(s.packetPath ? { packetPath: s.packetPath } : {}),
          ...(s.gapNotice ? { gap: s.gapNotice } : {}),
        }));
        if (currentArea) {
          return {
            area: currentArea,
            ...(generated.length > 0 ? { generated } : {}),
            ...(scoutFindings.length > 0 ? { scoutFindings } : {}),
          };
        }
        const [staged] = relevant;
        const slice = sliceById(sliceIds[0]);
        return {
          files: [staged.suggested],
          task: `${slice.title}: ${slice.objective}`,
          wiring: [slice.integration],
          ...(generated.length > 0 ? { generated } : {}),
          ...(scoutFindings.length > 0 ? { scoutFindings } : {}),
        };
      },
    }),
  },
  nodes: {
    prepare: compute({
      run: ({ input }) => {
        const parsed = parseInput(input);
        const sliceIds =
          parsed.area === "all" ? ALL_IDS : parsed.area ? AREAS[parsed.area] : [parsed.id!];
        const integrateAreas =
          parsed.area === "all"
            ? ["decisions", "comparison", "workbench"]
            : parsed.area
              ? [parsed.area]
              : [];
        return {
          sliceIds,
          integrateAreas,
          ...(parsed.area ? { area: parsed.area } : {}),
        };
      },
    }),
    next: compute({
      run: ({ outputs }) => {
        const { sliceIds } = outputs.prepare as { sliceIds: number[] };
        const prev = outputs.next as { index: number; completed: unknown[] } | undefined;
        const completed = prev ? [...prev.completed, outputs.stage] : [];
        const index = prev ? prev.index + 1 : 0;
        if (index < sliceIds.length) {
          return { route: "loop", index, id: sliceIds[index], completed };
        }
        return { route: "integrate", index, completed };
      },
    }),
    next_integrate: compute({
      run: ({ outputs }) => {
        const { integrateAreas } = outputs.prepare as { integrateAreas: string[] };
        const prev = outputs.next_integrate as { index: number; results: unknown[] } | undefined;
        const results = prev ? [...prev.results, (outputs.integrate as Out).output] : [];
        const index = prev ? prev.index + 1 : 0;
        if (integrateAreas.length === 0) {
          return index === 0
            ? { route: "run", index, results }
            : { route: "done", index, results };
        }
        if (index < integrateAreas.length) {
          return { route: "run", index, area: integrateAreas[index], results };
        }
        return { route: "done", index, results };
      },
    }),
    check_packet: compute({
      run: ({ outputs }) => {
        const packet = (outputs.scout as Out).output as Out;
        const packetPath = packet?.packet;
        if (typeof packetPath !== "string" || !packetPath.trim()) {
          throw Error("Scout receipt is missing packet path.");
        }
        const run = path.basename(path.dirname(packetPath));
        const digest = packet.digest;
        if (typeof digest !== "string" || !digest) {
          throw Error("Scout receipt is missing packet digest.");
        }
        const bytes = typeof packet.bytes === "number" ? packet.bytes : undefined;
        const sizeNotice =
          bytes !== undefined && bytes > NOTICE_BYTES
            ? `Packet is ${bytes} bytes (exceeds ${NOTICE_BYTES}-byte notice threshold).`
            : undefined;
        const gapNotice =
          typeof packet.gap === "string" && packet.gap.trim() ? packet.gap.trim() : undefined;
        if (sizeNotice) console.warn(`[run-slices] Notice (slice ${(outputs.next as Out).id}): ${sizeNotice}`);
        if (gapNotice) console.warn(`[run-slices] Gap notice (slice ${(outputs.next as Out).id}): ${gapNotice}`);
        const references = Array.isArray(packet.references) ? packet.references : [];
        const reason = typeof packet.reason === "string" ? packet.reason.trim() : "";
        return {
          run,
          digest,
          packetPath,
          references,
          reason,
          ...(bytes !== undefined ? { bytes } : {}),
          ...(sizeNotice ? { sizeNotice } : {}),
          ...(gapNotice ? { gapNotice } : {}),
        };
      },
    }),
    stage: action({
      statusDetail: "Save Fable code and stage new files without overwriting existing ones",
      effect: idempotentEffect("run-slices.stage"),
      timeoutMs: 30_000,
      run: ({ outputs, state }) => {
        const id = (outputs.next as Out).id as number;
        const slice = sliceById(id);
        const packet = outputs.check_packet as Out;
        const built = (outputs.build as Out).output as {
          code: string;
          file?: string;
          sizeNotice?: string;
        };
        const suggested = relativeFile(built.file ?? slice.target, "target");
        const dir = path.join(homedir(), ".pi/agent/workflows/build-part", state.runId, `slice-${id}`);
        mkdirSync(dir, { recursive: true, mode: 0o700 });
        const codePath = path.join(dir, path.basename(suggested));
        writeFileSync(codePath, built.code, { mode: 0o600 });

        const cwd = process.cwd();
        const target = path.resolve(cwd, suggested);
        if (path.relative(cwd, target).startsWith("..")) {
          throw Error(`Target is outside the project: ${suggested}`);
        }
        let copied = false;
        let existed = false;
        try {
          mkdirSync(path.dirname(target), { recursive: true });
          copyFileSync(codePath, target, constants.COPYFILE_EXCL);
          copied = true;
        } catch (error: any) {
          if (error?.code !== "EEXIST") throw error;
          if (readFileSync(target, "utf8") === built.code) copied = true;
          else existed = true;
        }

        const sizeNotice = packet.sizeNotice ?? built.sizeNotice;

        return {
          id,
          suggested,
          codePath,
          copied,
          existed,
          run: packet.run,
          digest: packet.digest,
          ...(packet.packetPath ? { packetPath: packet.packetPath } : {}),
          references: packet.references ?? [],
          reason: packet.reason ?? "",
          ...(typeof packet.bytes === "number" ? { bytes: packet.bytes } : {}),
          ...(sizeNotice ? { sizeNotice } : {}),
          ...(packet.gapNotice ? { gapNotice: packet.gapNotice } : {}),
        };
      },
    }),
    check_rust: compute({
      run: ({ outputs }) => {
        const ids = (outputs.prepare as Out).sliceIds as number[];
        const onlyComparison = ids.length === 1 && ids[0] === 7;
        return { route: onlyComparison ? "skip" : "install" };
      },
    }),
    install_sync: shell({
      statusDetail: "Build release binaries and sync to Mini + sab-air",
      effect: manualEffect("run-slices.install-sync"),
      timeoutMs: 1_200_000,
      exec: () => ({
        command: "sh",
        args: [
          "-c",
          'if [ "$(hostname -s)" = "sab-air" ]; then echo "Refusing cargo build on sab-air; sync to mini and run scripts/install-fork.sh on ssh mini." >&2; exit 2; fi; exec scripts/install-fork.sh',
        ],
        timeoutMs: 1_100_000,
        allowNonZeroExit: true,
      }),
      parse: (result) => ({
        status: result.exitCode === 0 ? "ok" : "failed",
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
      }),
    }),
    finish: compute({
      run: ({ outputs }) => {
        const staged = (outputs.next as Out).completed as Out[];
        const sizeNotices = staged
          .filter((s) => s.sizeNotice)
          .map((s) => ({ id: s.id, notice: s.sizeNotice }));
        const gapNotices = staged
          .filter((s) => s.gapNotice)
          .map((s) => ({ id: s.id, gap: s.gapNotice }));
        const installSync = outputs.install_sync ?? { status: "skipped" };
        return {
          outcome: installSync.status === "failed" ? "install_failed" : "ready_for_review",
          ...(outputs.prepare.area ? { area: outputs.prepare.area } : { id: outputs.prepare.sliceIds[0] }),
          slices: staged,
          ...(sizeNotices.length > 0 ? { sizeNotices } : {}),
          ...(gapNotices.length > 0 ? { gapNotices } : {}),
          integrate: (outputs.next_integrate as Out).results,
          installSync,
        };
      },
    }),
  },
  edges: [
    { from: "prepare", to: "next" },
    { from: "next", switch: { on: "$.route", cases: { loop: "scout", integrate: "next_integrate" } } },
    { from: "scout.packet", to: "check_packet" },
    { from: "check_packet", to: "build" },
    { from: "build.built", to: "stage" },
    { from: "stage", to: "next" },
    { from: "next_integrate", switch: { on: "$.route", cases: { run: "integrate", done: "check_rust" } } },
    { from: "integrate.integrated", to: "next_integrate" },
    { from: "check_rust", switch: { on: "$.route", cases: { install: "install_sync", skip: "finish" } } },
    { from: "install_sync", to: "finish" },
  ] as never,
});
