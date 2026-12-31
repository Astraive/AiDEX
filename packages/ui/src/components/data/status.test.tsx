import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { Meter } from "./Meter";
import { StatTile } from "./StatTile";

describe("StatTile", () => {
  test("a tone alone states no status", () => {
    for (const tone of ["success", "warning", "danger"] as const) {
      assert.doesNotMatch(renderToStaticMarkup(<StatTile label="Sandbox" value="Brokered" tone={tone} />), /<svg|role="img"/);
    }
  });

  test("shows the caller's status word as a named icon", () => {
    const html = renderToStaticMarkup(<StatTile label="Memory" value="14 GB" tone="warning" statusLabel="Nearly full" />);
    assert.match(html, /<svg[^>]*aria-label="Nearly full"/);
  });
});

describe("Meter", () => {
  const spoken = (element: React.ReactElement) => renderToStaticMarkup(element).match(/aria-valuetext="([^"]*)"/)?.[1];

  test("says the status its thresholds found", () => {
    assert.equal(spoken(<Meter label="Memory" value={80} />), "80%, warning");
    assert.equal(spoken(<Meter label="Memory" value={96} />), "96%, critical");
  });

  test("draws nothing when there is no limit", () => {
    for (const max of [0, -5, Number.NaN]) {
      const html = renderToStaticMarkup(<Meter label="Memory" value={3} max={max} />);
      assert.match(html, /aria-valuenow="0"/);
      assert.match(html, /aria-valuetext="0%"/);
    }
  });

  test("leaves the wording to a caller that fixes the tone", () => {
    assert.equal(spoken(<Meter label="Password strength" value={1} max={4} valueText="Weak" tone="danger" />), "Weak");
    assert.equal(spoken(<Meter label="Password strength" value={2} max={4} valueText="Fair" tone="warning" />), "Fair");
  });
});
