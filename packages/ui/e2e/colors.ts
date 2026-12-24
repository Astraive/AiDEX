import type { Locator } from "@playwright/test";

/**
 * Every color of every element drawn on a surface, also in shadow roots and of `::before`, `::after` and placeholders,
 * once none of them is on its way to another. Even with reduced motion a transition shows its first frame, so
 * right after a hover, a focus or another theme the computed style can still be the color from before.
 */
export function settledColors(surface: Locator): Promise<string[]> {
  return surface.evaluate(async (root) => {
    const inside = (node: Element | ShadowRoot): Element[] =>
      [...node.children].flatMap((child) => [child, ...(child.shadowRoot ? inside(child.shadowRoot) : []), ...inside(child)]);
    const elements = () => [root, ...(root.shadowRoot ? inside(root.shadowRoot) : []), ...inside(root)];
    const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

    /**
     * On the whole page, since a surface can inherit a color that is changing. Left out is what never ends: a
     * spinner, and an effect that follows a scroll position instead of the time.
     */
    const moving = () => {
      const roots: DocumentOrShadowRoot[] = [document, ...elements().flatMap(({ shadowRoot }) => shadowRoot ?? [])];
      return roots
        .flatMap((where) => where.getAnimations())
        .filter(({ effect, playState, timeline }) => playState === "running" && timeline === document.timeline && effect?.getComputedTiming().endTime !== Infinity);
    };
    // A change takes a frame to start its transitions, and what a transition ends with can start the next one.
    for (let still = 0; still < 2; still++) {
      await frame();
      const running = moving();
      if (running.length === 0) continue;
      await Promise.allSettled(running.map(({ finished }) => finished));
      still = -1;
    }

    // Not the variables, which draw nothing by themselves.
    const names = [...getComputedStyle(root)].filter((name) => /^(?!--).*(?:color|fill|stroke|shadow|image|scheme)/.test(name));
    const colors = (element: Element, part = "") => {
      const style = getComputedStyle(element, part || null);
      if (part && part !== "::placeholder" && style.content === "none") return [];
      return [`${element.tagName}${part} ${names.map((name) => `${name}: ${style.getPropertyValue(name)}`).join("; ")}`];
    };
    // What is not drawn, such as the content of a closed panel, can keep a style from earlier.
    const drawn = elements().filter((element) => element.checkVisibility());
    return drawn.flatMap((element) => [
      ...colors(element),
      ...colors(element, "::before"),
      ...colors(element, "::after"),
      ...(element.matches("input, textarea") ? colors(element, "::placeholder") : []),
    ]);
  });
}
