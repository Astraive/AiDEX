import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { AsyncView, type AsyncViewProps } from "./AsyncView";

type Props = Partial<Omit<AsyncViewProps<string[]>, "children">>;

const render = (props: Props) =>
  renderToStaticMarkup(
    <AsyncView<string[]> data={undefined} empty={<p>No projects yet</p>} {...props}>
      {(items) => <ul>{items.map((item) => <li key={item}>{item}</li>)}</ul>}
    </AsyncView>,
  );

const EMPTY = /No projects yet/;
const ERROR = /Couldn&#x27;t load this/;

describe("AsyncView", () => {
  test("shows the error, not the empty state, when a failed read left nothing", () => {
    // Every way of having no rows: never read, read as empty earlier, or read as null.
    for (const data of [undefined, [], null as unknown as string[]]) {
      const html = render({ data, error: "The service did not answer." });
      assert.match(html, ERROR);
      assert.match(html, /The service did not answer\./);
      assert.match(html, /role="alert"/);
      assert.doesNotMatch(html, EMPTY);
    }
  });

  test("an error without a message is still an error", () => {
    const html = render({ data: [], error: "" });
    assert.match(html, ERROR);
    assert.doesNotMatch(html, EMPTY);
  });

  test("offers a retry only when it can read again", () => {
    assert.match(render({ error: "Failed.", onRetry: () => {} }), /<button[^>]*>.*Try again/);
    assert.doesNotMatch(render({ error: "Failed." }), /<button/);
  });

  test("an empty state needs a read that succeeded", () => {
    assert.match(render({ data: [] }), EMPTY);
    assert.doesNotMatch(render({}), EMPTY);
    assert.doesNotMatch(render({ loading: true }), EMPTY);
  });

  test("says it is loading until the first read ends", () => {
    for (const html of [render({}), render({ loading: true })]) {
      assert.match(html, /role="status"/);
      assert.match(html, /Loading/);
    }
  });

  test("a result already read as empty stays up during the next read", () => {
    const html = render({ data: [], loading: true });
    assert.match(html, EMPTY);
    assert.doesNotMatch(html, /Loading/);
  });

  test("a retry that is running cannot be started again", () => {
    for (const data of [undefined, ["Website"]]) {
      const button = (loading: boolean) => render({ data, loading, error: "Failed.", onRetry: () => {} }).match(/<button[^>]*>/)![0];
      assert.match(button(true), /aria-disabled="true"|disabled=""/);
      assert.doesNotMatch(button(false), /aria-disabled="true"|disabled=""/);
    }
  });

  test("locked hides content read earlier, and every other state", () => {
    const html = render({ data: ["Secret plan"], locked: true, offline: true, error: "Failed." });
    assert.match(html, /Unlock the drive vault/);
    assert.doesNotMatch(html, /Secret plan/);
    assert.doesNotMatch(html, ERROR);
  });

  test("offline replaces the empty state and the error", () => {
    const html = render({ data: [], offline: true, error: "Failed." });
    assert.match(html, /You&#x27;re offline/);
    assert.doesNotMatch(html, EMPTY);
    assert.doesNotMatch(html, ERROR);
  });

  test("keeps content from an earlier read, with the problem above it", () => {
    for (const [props, message] of [
      [{ error: "The service did not answer." }, /out of date\. The service did not answer\./],
      [{ offline: true }, /offline\. This may be out of date\./],
    ] as const) {
      const html = render({ data: ["Website"], ...props });
      assert.match(html, /role="alert"/);
      assert.match(html, message);
      assert.match(html, /<li>Website<\/li>/);
    }
  });

  test("shows content while a new read runs", () => {
    const html = render({ data: ["Website"], loading: true });
    assert.match(html, /<li>Website<\/li>/);
    assert.doesNotMatch(html, /Loading/);
  });

  test("each state can be replaced by its own slot", () => {
    const slots: Props = {
      loadingView: "loading slot",
      errorView: "error slot",
      lockedView: "locked slot",
      offlineView: "offline slot",
    };
    assert.match(render(slots), /loading slot/);
    assert.equal(render({ ...slots, error: "x" }), "error slot");
    assert.equal(render({ ...slots, offline: true }), "offline slot");
    assert.equal(render({ ...slots, locked: true }), "locked slot");
  });

  test("decides what empty means for a result that is not a list", () => {
    const html = renderToStaticMarkup(
      <AsyncView data={{ total: 0 }} isEmpty={(data) => data.total === 0} empty="nothing yet">
        {(data) => <p>{data.total}</p>}
      </AsyncView>,
    );
    assert.equal(html, "nothing yet");
  });
});
