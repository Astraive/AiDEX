import type { Browser, Page } from "@playwright/test";
import { expect, test } from "./gallery";

test.use({ section: "transcript" });

/** The longest a frame may take on the way, in milliseconds. */
const FRAME_LIMIT = 100;
const WHEEL_STEPS = 30;

// Two things take the browser longer than a frame with 2,000 rows, so the tests here do without them: finding
// an element by its role, and an expectation that fails at first, for which Playwright describes the whole
// page each time it looks. Counting elements is free of both.
const viewport = (page: Page) => page.locator("[data-chat-viewport]");
const row = (page: Page, id: string) => page.locator(`[data-row="${id}"]`);
const jump = (page: Page) => page.locator('[data-slot="message-scroller"] > button');
const expectFollowing = (page: Page, following: boolean) =>
  expect(page.locator(`[data-chat-viewport][data-following="${following}"]`)).toHaveCount(1);
const expectInView = (page: Page, id: string) =>
  expect
    .poll(() =>
      row(page, id).evaluateAll(([element]) => {
        const box = element?.getBoundingClientRect();
        const view = element?.closest("[data-chat-viewport]")!.getBoundingClientRect();
        return box !== undefined && box.bottom > view.top && box.top < view.bottom;
      }),
    )
    .toBe(true);
/** All rows are in the page, also the oldest. */
const ready = (page: Page, count = 2000) => expect(page.locator("[data-row]")).toHaveCount(count, { timeout: 60_000 });

type TraceEvent = { name: string; pid: number; tid: number; ts: number; tts?: number; dur?: number; tdur?: number };

/**
 * Milliseconds from the moment the browser asks the page for a frame until the page has it ready, by the clock
 * and by what the page itself worked in that time. Time in which nothing changes on the page does not count,
 * because no frame is asked for.
 */
function frameTimes(events: TraceEvent[]): { clock: number[]; work: number[] } {
  const inOrder = (name: string) => events.filter((event) => event.name === name).sort((a, b) => a.ts - b.ts);
  // The browser draws nothing for other pages meanwhile, so the busiest thread is the one of this page.
  const threads = Map.groupBy(inOrder("Commit").filter((event) => event.tts !== undefined), (event) => `${event.pid}:${event.tid}`);
  const commits = [...threads.values()].sort((a, b) => b.length - a.length)[0] ?? [];
  const tasks = inOrder("RunTask").filter(
    (event) => event.pid === commits[0]?.pid && event.tid === commits[0].tid && event.dur !== undefined && event.tdur !== undefined,
  );
  /** How long the page had worked in all at that moment, which can be in the middle of a task. */
  const workedAt = (time: number) => {
    const task = tasks.findLast((event) => event.ts <= time);
    return task && task.tts! + task.tdur! * Math.min(1, (time - task.ts) / Math.max(1, task.dur!));
  };
  const clock: number[] = [];
  const work: number[] = [];
  for (const request of inOrder("RequestMainThreadFrame")) {
    const commit = commits.find((event) => event.ts >= request.ts);
    const before = workedAt(request.ts);
    if (request.pid !== commit?.pid || before === undefined) continue;
    clock.push((commit.ts - request.ts) / 1000);
    work.push((commit.tts! - before) / 1000);
  }
  return { clock, work };
}

/**
 * Measures the frames while `work` runs, and how far the end was from the bottom edge each time the content
 * had grown, as painted: this observer runs after the one that keeps the end in view.
 */
async function measure(browser: Browser, page: Page, work: () => Promise<void>) {
  await page.evaluate(() => {
    const view = document.querySelector("[data-chat-viewport]")!;
    let furthest = 0;
    const observer = new ResizeObserver(() => {
      furthest = Math.max(furthest, view.scrollHeight - view.clientHeight - view.scrollTop);
    });
    observer.observe(view.firstElementChild!);
    Object.assign(window, {
      stopWatching: () => {
        observer.disconnect();
        return furthest;
      },
    });
  });
  await browser.startTracing(page, {
    categories: ["disabled-by-default-devtools.timeline", "disabled-by-default-devtools.timeline.frame"],
  });
  await work();
  const trace = JSON.parse((await browser.stopTracing()).toString()) as { traceEvents: TraceEvent[] };
  const furthest = await page.evaluate(() => (window as unknown as { stopWatching: () => number }).stopWatching());
  return { ...frameTimes(trace.traceEvents), furthest };
}

function describeTimes(times: number[]): string {
  const sorted = [...times].sort((a, b) => a - b);
  const at = (share: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))].toFixed(0);
  return `longest ${at(1)} ms, 95% under ${at(0.95)} ms, median ${at(0.5)} ms`;
}

/** Another program can take the computer for a moment in one run, a slow page is slow in all of them. */
const RUNS = 3;

test("2,000 rows stream without a dropped frame over 100 ms", async ({ gallery: page, browser }, info) => {
  test.setTimeout(400_000);
  /** The longest frame of each part, from the run in which that was shortest. */
  const longest = new Map<string, number>();
  const phase = async (name: string, work: () => Promise<void>) => {
    const { clock, work: own, furthest } = await measure(browser, page, work);
    expect(own.length, `frames while ${name}`).toBeGreaterThan(5);
    const line = `${name}: ${own.length} frames; work per frame ${describeTimes(own)}; by the clock ${describeTimes(clock)}`;
    info.annotations.push({ type: "frames", description: line });
    console.log(line);
    // The work the page does for a frame, not the time on the clock: that one also counts whatever else the
    // computer did in between, such as other tests. On a computer with nothing else to do they are the same.
    longest.set(name, Math.min(longest.get(name) ?? Infinity, Math.max(...own)));
    return furthest;
  };

  for (let run = 0; run < RUNS; run += 1) {
    await page.reload();
    await expectInView(page, "row-1999");
    expect(await phase("filling in the history", () => ready(page))).toBeLessThanOrEqual(1);
    await page.getByRole("button", { name: "Stream" }).click();
    expect(await phase("streaming at the end", () => page.waitForTimeout(6000))).toBeLessThanOrEqual(1);
    await viewport(page).hover();
    await phase("scrolling up while streaming", async () => {
      for (let step = 0; step < WHEEL_STEPS; step += 1) {
        await page.mouse.wheel(0, -900);
        await page.waitForTimeout(60);
      }
    });
    await phase("jumping back", async () => {
      await jump(page).click();
      await expect(jump(page)).toHaveCount(0);
      await page.waitForTimeout(1000);
    });
    if (Math.max(...longest.values()) < FRAME_LIMIT) break;
  }
  for (const [name, time] of longest) expect(time, name).toBeLessThan(FRAME_LIMIT);
});

/** A row in the middle of the visible part and where it is. */
async function rowInView(page: Page) {
  const box = (await viewport(page).boundingBox())!;
  return page.evaluate(
    ([x, y]) => {
      const row = document.elementsFromPoint(x, y).map((element) => element.closest("[data-row]")).find(Boolean)!;
      return { id: row.getAttribute("data-row")!, top: row.getBoundingClientRect().top };
    },
    [box.x + box.width / 2, box.y + box.height / 2],
  );
}
const topOf = (page: Page, id: string) => row(page, id).evaluate((element) => element.getBoundingClientRect().top);
const rowCount = async (page: Page) => Number(await page.getByTestId("count").textContent());

test.describe("the place in the transcript", () => {
  // Every test waits for 2,000 rows, which takes a while when the tests run next to each other.
  test.slow();

  test("reading further up stays still while a reply streams in", async ({ gallery: page }) => {
    await ready(page);
    await page.getByRole("button", { name: "Stream" }).click();
    await viewport(page).hover();
    await page.mouse.wheel(0, -4000);
    await expect(jump(page)).toHaveCount(1);
    await page.waitForTimeout(300);
    const { id, top } = await rowInView(page);
    const before = await rowCount(page);
    await expect.poll(() => rowCount(page), { timeout: 20_000 }).toBeGreaterThan(before + 8);
    expect(Math.abs((await topOf(page, id)) - top)).toBeLessThanOrEqual(1);
    await expect(jump(page)).toContainText("new messages below");

    await jump(page).click();
    await expect(jump(page)).toHaveCount(0);
    const last = await rowCount(page);
    await expect.poll(() => rowCount(page), { timeout: 20_000 }).toBeGreaterThan(last + 2);
    await expectFollowing(page, true);
  });

  test("a small step up is enough to stop following", async ({ gallery: page }) => {
    await ready(page);
    await viewport(page).hover();
    // Close enough to the end to still count as being there.
    await page.mouse.wheel(0, -8);
    await expectFollowing(page, false);
    await page.waitForTimeout(300);
    await expectFollowing(page, false);
    const { id, top } = await rowInView(page);
    await page.getByRole("button", { name: "Stream" }).click();
    await expect.poll(() => rowCount(page), { timeout: 20_000 }).toBeGreaterThan(2004);
    expect(Math.abs((await topOf(page, id)) - top)).toBeLessThanOrEqual(1);
    await expect(jump(page)).toHaveCount(1);

    // Back at the end, the view follows again.
    await page.getByRole("button", { name: "Stop" }).click();
    await viewport(page).hover();
    await page.mouse.wheel(0, 100_000);
    await expectFollowing(page, true);
  });

  test("a step up counts also when the end has just moved", async ({ gallery: page }) => {
    await ready(page);
    await page.getByRole("button", { name: "Stream" }).click();
    const following = await viewport(page).evaluate(
      (view) =>
        new Promise<string | null>((resolve) => {
          const top = view.scrollTop;
          // Runs right after the view moved to the new end, before the browser reports that movement.
          const observer = new MutationObserver(() => {
            if (view.scrollTop === top) return;
            observer.disconnect();
            view.dispatchEvent(new WheelEvent("wheel", { deltaY: -400, bubbles: true }));
            [...document.querySelectorAll("button")].find((button) => button.textContent === "Stop")!.click();
            setTimeout(() => resolve(view.getAttribute("data-following")), 1000);
          });
          observer.observe(view, { childList: true, characterData: true, subtree: true });
        }),
    );
    expect(following).toBe("false");
  });

  test("earlier messages load above without moving the ones in view", async ({ gallery: page }) => {
    await ready(page);
    // Close enough to the top for the next page to load, and not at the very top.
    await viewport(page).evaluate((element) => element.scrollTo({ top: 200 }));
    const { id, top } = await rowInView(page);
    await ready(page, 2100);
    expect(Math.abs((await topOf(page, id)) - top)).toBeLessThanOrEqual(1);

    // Also from the very top, where there is no row above to hold on to.
    await viewport(page).evaluate((element) => element.scrollTo({ top: 0 }));
    const first = await page.locator("[data-row]").first().getAttribute("data-row");
    await expectInView(page, first!);
    await ready(page, 2200);
    await expectInView(page, first!);
    await expect(page.getByRole("button", { name: "Load earlier messages" })).toHaveCount(0);
  });

  test("opening a tool call keeps its line where it is", async ({ gallery: page }) => {
    await ready(page);
    const line = row(page, "row-1997").getByRole("button");
    await expect(line).toBeInViewport();
    const top = (await line.boundingBox())!.y;
    await line.click();
    await expect(line).toHaveAttribute("aria-expanded", "true");
    await page.waitForTimeout(500);
    expect(Math.abs((await line.boundingBox())!.y - top)).toBeLessThanOrEqual(1);
  });

  test("the scroll area opens at the end and the keyboard scrolls it", async ({ gallery: page }) => {
    await expectInView(page, "row-1999");
    await ready(page);
    await expectInView(page, "row-1999");
    await viewport(page).focus();
    await page.keyboard.press("Home");
    await expectInView(page, "row-0");
    await page.keyboard.press("End");
    await expectInView(page, "row-1999");
    await expect(jump(page)).toHaveCount(0);
  });
});
