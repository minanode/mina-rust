import { describe, expect, test } from "vitest";

import recorded from "./fixtures/producer-attempts-devnet-3610.json";
import { parseProducerStats, upcomingWonSlots, type Attempt } from "./producer";
import {
  attemptReport,
  attemptReports,
  binomialRange,
  epochExpectations,
  productionSummary,
  reportsStake,
  slotDurationMs,
  winProbability,
} from "./production";

// Recorded from a devnet producer (port 3610), the slots ahead cut to 24:
// three canonical blocks, three that lost to another block, one orphaned, and
// the next won slot scheduled. Its uptime then was long enough to include
// them all.
const stats = parseProducerStats(recorded)!;
const UPTIME = 7 * 3600;

function bySlot(slot: number) {
  return attemptReports(stats, UPTIME).find(
    r => r.attempt.wonSlot.globalSlot === slot,
  )!;
}

test("devnet slots are 90 s, as the node's slot times show", () => {
  expect(slotDurationMs(stats)).toBe(90_000);
});

test("each recorded attempt has its outcome in words", () => {
  const outcomes = attemptReports(stats, UPTIME).map(r => [
    r.attempt.wonSlot.globalSlot,
    r.outcome,
  ]);
  expect(outcomes).toEqual([
    [62780, "upcoming"],
    [62777, "orphaned"],
    [62773, "lostTie"],
    [62767, "lostTie"],
    [62764, "canonical"],
    [62750, "canonical"],
    [62736, "canonical"],
    [62720, "lostTie"],
  ]);
  // Confirmed from 15 blocks on top, as included SNARK work is.
  expect(bySlot(62736).label).toBe("Confirmed");
  expect(bySlot(62736).reason).toBe("In the best chain when last seen.");
  expect(bySlot(62736).note).toBe("19 blocks on top when last seen");
  expect(bySlot(62750).label).toBe("Pending");
  expect(bySlot(62750).note).toBe("12 of 15 blocks on top when last seen");
  expect(bySlot(62773).label).toBe("Lost the tie");
  expect(bySlot(62773).reason).toBe("Another block won. Ours was never sent.");
  expect(bySlot(62773).note).toBe("Another block won");
  expect(bySlot(62777).reason).toMatch(/#579109/);
});

test("a dropped attempt whose hash is in the chain is not a lost tie", () => {
  const raw = structuredClone(recorded) as { attempts: unknown[] };
  const i = raw.attempts.findIndex(
    a =>
      (a as { won_slot: { global_slot: number } }).won_slot.global_slot ===
      62773,
  );
  raw.attempts[i] = {
    ...(raw.attempts[i] as object),
    matching_block_confirmations: 0,
  };
  const reports = attemptReports(parseProducerStats(raw)!, UPTIME);
  const r = reports.find(r => r.attempt.wonSlot.globalSlot === 62773)!;
  expect(r).toMatchObject({
    outcome: "matched",
    label: "Matching block in chain",
    reason:
      "This attempt was dropped. A block with the same hash is in the chain.",
    note: "This attempt was dropped",
    sent: false,
    ended: true,
  });
  expect(productionSummary(reports, [])).toMatchObject({
    won: 7,
    produced: 4,
    lostTie: 2,
    matched: 1,
    missed: 0,
  });
});

test("the applied chain must cover the block and its recorded depth", () => {
  const attempts = attemptReports(
    { ...stats, rootHeight: 579098, bestTipHeight: 579110 },
    1,
  );
  const at = (height: number) =>
    attempts.find(r => r.attempt.block?.height === height)!;
  expect(at(579091).previousRun).toBe(true);
  expect(at(579091).note).toBe("19 blocks on top when last seen");
  expect(at(579098).note).toBe("12 of 15 blocks on top");
  expect(at(579102).note).toBe("8 of 15 blocks on top");

  const block = at(579091).attempt;
  const ctx = {
    nowMs: stats.currentTimeMs!,
    startedMs: null,
    rootHeight: 579092,
    bestTipHeight: 579381,
  };
  expect(attemptReport({ ...block, confirmations: 290 }, ctx).note).toBe(
    "290 blocks on top when last seen",
  );
  expect(attemptReport({ ...block, confirmations: 1 }, ctx)).toMatchObject({
    label: "Last seen in chain",
    note: "1 block on top",
    outcome: "canonical",
    sent: true,
  });
  expect(attemptReport({ ...block, confirmations: 14 }, ctx)).toMatchObject({
    label: "Last seen in chain",
    note: "14 blocks on top",
  });
  // The node still counts on a chain shorter than k, though its root passed
  // the block.
  expect(
    attemptReport(
      { ...block, confirmations: 2 },
      { ...ctx, bestTipHeight: 579093 },
    ).label,
  ).toBe("Pending");
  // From 15 on top it was confirmed, however long ago.
  expect(attemptReport({ ...block, confirmations: 15 }, ctx)).toMatchObject({
    label: "Confirmed",
    note: "15 blocks on top when last seen",
  });
  // At the root, or while the node has no chain yet, it can still move on.
  for (const rootHeight of [579091, 1, null]) {
    expect(
      attemptReport({ ...block, confirmations: 1 }, { ...ctx, rootHeight }),
    ).toMatchObject({
      label: "Pending",
      note: "1 of 15 blocks on top when last seen",
    });
  }
  for (const bounds of [
    { rootHeight: 1, bestTipHeight: 1 },
    { rootHeight: null, bestTipHeight: 579110 },
    { rootHeight: 579091, bestTipHeight: null },
    { rootHeight: 579091, bestTipHeight: 579105 },
  ]) {
    expect(attemptReport(block, { ...ctx, ...bounds }).note).toBe(
      "19 blocks on top when last seen",
    );
  }
});

test("a canonical block's stages, against its slot", () => {
  const r = bySlot(62736);
  expect(r.stages.map(s => s.state)).toEqual(Array(7).fill("done"));
  // The first stage is when the producer scheduled the attempt, not the
  // VRF evaluation.
  expect(r.stages[0]).toMatchObject({ key: "scheduled", label: "Scheduled" });
  const offset = Object.fromEntries(
    r.stages.map(s => [s.key, Math.round((s.offsetMs ?? NaN) / 100) / 10]),
  );
  // Built and proving from 5.75 s before the slot; out 3.9 s into it.
  expect(offset).toMatchObject({
    built: -5.7,
    proofStart: -5.7,
    proofEnd: 2.8,
    injected: 3.1,
    applied: 3.8,
    broadcast: 3.9,
  });
  expect(r.proofMs).toBeCloseTo(8592, -1);
  expect(r.broadcastOffsetMs).toBeCloseTo(3900, -2);
  expect(r.sent).toBe(true);
});

test("a lost tie stops at the proof and is never sent", () => {
  const r = bySlot(62773);
  expect(r.stages.map(s => s.state)).toEqual([
    "done",
    "done",
    "done",
    "stopped",
    "skipped",
    "skipped",
    "skipped",
  ]);
  expect(r.sent).toBe(false);
  expect(r.proofMs).toBeNull();
  expect(r.discardedOffsetMs).toBeCloseTo(1500, -2);
});

test("the scheduled slot is upcoming, its stages to come", () => {
  const r = bySlot(62780);
  expect(r.label).toBe("Scheduled");
  // Before the slot begins nothing is under way: every stage after
  // Scheduled waits.
  expect(r.stages.map(s => s.state)).toEqual([
    "done",
    "pending",
    "pending",
    "pending",
    "pending",
    "pending",
    "pending",
  ]);
});

test("the summary counts each outcome once", () => {
  const reports = attemptReports(stats, UPTIME);
  const s = productionSummary(reports, upcomingWonSlots(stats));
  expect(s).toMatchObject({
    won: 7,
    // The scheduled slot and the 24 listed ahead.
    ahead: 25,
    produced: 4,
    canonical: 3,
    orphaned: 1,
    lostTie: 3,
    matched: 0,
    missed: 0,
    producing: 0,
    coinbase: 3 * 360_000_000_000,
  });
  // Four proofs: 8.6, 9.0, 9.1 and 9.2 s.
  expect(s.proof?.count).toBe(4);
  expect(s.proof?.median).toBeCloseTo(9050, -2);
  expect(s.proof?.worst).toBeCloseTo(9240, -2);
  // Out 3.4 to 4.2 s into the slot.
  expect(s.broadcast?.median).toBeCloseTo(3670, -2);
  expect(s.broadcast?.worst).toBeCloseTo(4180, -2);
  expect(s.sinceMs).toBe(stats.attempts.at(-1)!.wonSlot.slotTimeMs);
});

describe("attempts from before the node's latest start", () => {
  const slotStart = stats.attempts.find(a => a.wonSlot.globalSlot === 62780)!;
  const later = (slotStart.wonSlot.slotTimeMs ?? 0) + 10 * 60_000;
  const ctx = { nowMs: later, startedMs: later - 60_000 };

  test("a scheduled slot that passed while the node was down is missed", () => {
    const r = attemptReport(slotStart, ctx);
    expect(r).toMatchObject({ outcome: "missed", interrupted: true });
    expect(r.reason).toMatch(/restarted before the slot came/);
  });

  test("a half-made block is missed, interrupted", () => {
    const half: Attempt = { ...slotStart, status: "ProofCreatePending" };
    expect(attemptReport(half, ctx)).toMatchObject({
      outcome: "missed",
      interrupted: true,
    });
    // In this run it is still being made.
    expect(attemptReport(half, { ...ctx, startedMs: null }).outcome).toBe(
      "producing",
    );
  });

  test("a sent block whose fate the node didn't see says so", () => {
    const sent = stats.attempts.find(a => a.status === "Canonical")!;
    const r = attemptReport(
      { ...sent, status: "Committed", confirmations: null },
      { nowMs: later, startedMs: later - 60_000 },
    );
    expect(r).toMatchObject({ outcome: "broadcast", sent: true });
    expect(r.reason).toMatch(/restarted before it saw/);
  });
});

describe("a restart just before a won slot", () => {
  // Restarted 60 s ago: slot 62780's attempt, scheduled 266 s before the
  // slot, is the last run's; the slot starts in 77 s.
  const UP = 60;
  const startedMs = stats.currentTimeMs! - UP * 1000;

  test("the last run's scheduled attempt is shown as such, not as active", () => {
    const r = bySlotAt(62780, stats);
    expect(r).toMatchObject({
      outcome: "previousRun",
      label: "From before the restart",
      previousRun: true,
      ended: false,
    });
    expect(r.reason).toMatch(/hasn't found the slot/);
    // Not the next won slot: this run hasn't scheduled it.
    expect(upcomingWonSlots(stats, startedMs)[0]).toMatchObject({
      globalSlot: stats.futureWonSlots[0].globalSlot,
      scheduled: false,
    });
    expect(stats.futureWonSlots[0].globalSlot).toBe(62793);
    const s = productionSummary(attemptReports(stats, UP), []);
    expect(s.won).toBe(7);
  });

  test("once this run finds the slot, it says it will schedule it", () => {
    const found = { ...stats, futureWonSlots: [scheduled.wonSlot] };
    expect(bySlotAt(62780, found).reason).toMatch(/found the slot too/);
  });

  test("once this run schedules the slot again, its attempt replaces the last run's", () => {
    const again = {
      ...scheduled,
      times: { ...scheduled.times, scheduled: stats.currentTimeMs! - 10_000 },
    };
    const rescheduled = { ...stats, attempts: [again, ...stats.attempts] };
    const reports = attemptReports(rescheduled, UP).filter(
      r => r.attempt.wonSlot.globalSlot === 62780,
    );
    expect(reports).toHaveLength(1);
    expect(reports[0]).toMatchObject({
      outcome: "upcoming",
      previousRun: false,
    });
    expect(upcomingWonSlots(rescheduled, startedMs)[0]).toMatchObject({
      globalSlot: 62780,
      scheduled: true,
    });
  });

  test("a block the restart stopped, for a slot not over, is from before it too", () => {
    const proving = { ...scheduled, status: "ProofCreatePending" };
    const r = attemptReport(proving, {
      nowMs: stats.currentTimeMs!,
      startedMs,
    });
    expect(r).toMatchObject({ outcome: "previousRun", interrupted: false });
  });

  const scheduled = stats.attempts.find(a => a.status === "Scheduled")!;
  function bySlotAt(slot: number, s: typeof stats) {
    return attemptReports(s, UP).find(
      r => r.attempt.wonSlot.globalSlot === slot,
    )!;
  }
});

test("an old build reports no stake: no expected wins", () => {
  expect(reportsStake(stats.vrfEpochs)).toBe(false);
  expect(epochExpectations(stats.vrfEpochs)).toEqual([]);
  expect(stats.vrfEpochs.map(e => [e.epoch, e.evaluatedSlots])).toEqual([
    [8, 1569],
    [9, 7140],
  ]);
});

test("expected wins from the stake, against those found", () => {
  const withStake = parseProducerStats({
    ...recorded,
    vrf_stats: {
      "9": {
        total_slots: 7140,
        evaluated_slots: 7140,
        won_slots: 449,
        // 8.2% of the stake.
        delegated_stake: 82_000_000_000_000_000,
        total_currency: 1_000_000_000_000_000_000,
        delegators: 3,
      },
    },
  })!;
  expect(reportsStake(withStake.vrfEpochs)).toBe(true);
  const [e] = epochExpectations(withStake.vrfEpochs);
  expect(e.share).toBeCloseTo(0.082, 6);
  expect(e.perSlot).toBeCloseTo(1 - Math.pow(0.25, 0.082), 9);
  expect(e.expected).toBeCloseTo(7140 * e.perSlot, 6);
  expect(e.expected).toBeCloseTo(767.2, 1);
  // The binomial's central 95%: about two standard deviations (26) either
  // side with this many wins.
  expect(e.low).toBeGreaterThan(710);
  expect(e.low).toBeLessThan(720);
  expect(e.high).toBeGreaterThan(815);
  expect(e.high).toBeLessThan(825);
  expect(e.found).toBe(449);
});

test("the chance of a win per slot", () => {
  expect(winProbability(1, 1)).toBeCloseTo(0.75, 12);
  expect(winProbability(0, 1)).toBe(0);
  expect(winProbability(1, 0)).toBe(0);
  expect(winProbability(1, 100)).toBeCloseTo(0.013767, 6);
});

/** P(X = k) for X ~ Binomial(n, p), directly: for small n only. */
function pmf(n: number, p: number, k: number): number {
  let c = 1;
  for (let i = 0; i < k; i++) c = (c * (n - i)) / (i + 1);
  return c * Math.pow(p, k) * Math.pow(1 - p, n - k);
}

test("the 95% range is exact and tight, for few slots and few wins", () => {
  // 20 slots at 5%: one win expected; 0 to 3 holds 98%, and 0 to 2 only
  // 92%, so the range is 0 to 3.
  expect(binomialRange(20, 0.05)).toEqual([0, 3]);
  for (const [n, p] of [
    [20, 0.05],
    [10, 0.5],
    [50, 0.013767],
    [100, 0.2],
    [300, 0.01],
  ]) {
    const [low, high] = binomialRange(n, p);
    let below = 0;
    for (let k = 0; k < low; k++) below += pmf(n, p, k);
    let above = 0;
    for (let k = high + 1; k <= n; k++) above += pmf(n, p, k);
    expect(below).toBeLessThanOrEqual(0.025 + 1e-12);
    expect(above).toBeLessThanOrEqual(0.025 + 1e-12);
    // Tight: one step in on either side leaves more than 2.5% out.
    if (low > 0) expect(below + pmf(n, p, low)).toBeGreaterThan(0.025);
    if (high < n) expect(above + pmf(n, p, high)).toBeGreaterThan(0.025);
  }
  expect(binomialRange(0, 0.1)).toEqual([0, 0]);
  expect(binomialRange(100, 0)).toEqual([0, 0]);
});
