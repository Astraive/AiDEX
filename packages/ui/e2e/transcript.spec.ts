import type { Browser, Page } from "@playwright/test";
import { expect, test } from "./gallery";

test.use({ section: "transcript" });

/** The longest a frame may take on the way, in milliseconds. */
const FRAME_LIMIT = 100;
const WHEEL_STEPS = 30;

// Plain selectors: finding an element by its role takes the browser longer than a frame with 2,000 rows.
const viewport = (page: Page) => page.locator("[data-chat-viewport]");
const row = (page: Page, id: string) => page.locator(`[data-row="${id}"]`);
const jump = (page: Page) => page.locator('[data-slot="message-scroller"] > button');
/** All rows are in the page, also the oldest. */
const ready = (page: Page, count = 2000) => expect(page.locator("[data-row]")).toHaveCount(count, { timeout: 60_000 });

type TraceEvent = { name: string; pid: number; tid: number; ts: number; tts?: number; dur?: number; tdur?: number };

/** Milliseconds between the frames of the page, by the clock and by what the page itself worked for. */
function frameTimes(events: TraceEvent[]): { clock: number[]; work: number[] } {
  const commits = events.filter((event) => event.name === "Commit" && event.tts !== undefined).sort((a, b) => a.ts - b.ts);
  // The browser draws nothing for other pages meanwhile, so the busiest thread is the one of this page.
  const threads = Map.groupBy(commits, (event) => `${event.pid}:${event.tid}`);
  const own = [...threads.values()].sort((a, b) => b.length - a.length)[0] ?? [];
  const between = (read: (event: TraceEvent) => number) => own.slice(1).map((event, index) => (read(event) - read(own[index])) / 1000);
  return { clock: between((event) => event.ts), work: between((event) => event.tts!) };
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
  await browser.startTracing(page, { categories: ["disabled-by-default-devtools.timeline"] });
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

test("2,000 rows stream without a dropped frame over 100 ms", async ({ gallery: page, browser }, info) => {
  test.setTimeout(180_000);
  const phase = async (name: string, work: () => Promise<void>) => {
    const { clock, work: own, furthest } = await measure(browser, page, work);
    expect(own.length, `frames while ${name}`).toBeGreaterThan(5);
    const line = `${name}: ${own.length} frames; work per frame ${describeTimes(own)}; by the clock ${describeTimes(clock)}`;
    info.annotations.push({ type: "frames", description: line });
    console.log(line);
    // The work the page does for a frame, not the time on the clock: that one also counts whatever else the
    // computer did in between, such as other tests. On a computer with nothing else to do they are the same.
    expect(Math.max(...own), name).toBeLessThan(FRAME_LIMIT);
    return furthest;
  };

  await page.reload();
  await expect(row(page, "row-1999")).toBeVisible();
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
    await page.waitForTimeout(500);
  });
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
    await expect(jump(page)).toBeVisible();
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
    await expect(viewport(page)).toHaveAttribute("data-following", "true");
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
    await expect(page.locator("[data-row]").first()).toBeInViewport();
    const first = await page.locator("[data-row]").first().getAttribute("data-row");
    await ready(page, 2200);
    await expect(row(page, first!)).toBeInViewport();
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
    await expect(row(page, "row-1999")).toBeInViewport();
    await ready(page);
    await expect(row(page, "row-1999")).toBeInViewport();
    await viewport(page).focus();
    await page.keyboard.press("Home");
    await expect(row(page, "row-0")).toBeInViewport();
    await page.keyboard.press("End");
    await expect(row(page, "row-1999")).toBeInViewport();
    await expect(jump(page)).toHaveCount(0);
  });
});
