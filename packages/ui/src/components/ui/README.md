# Vendored UI SDK components

These files, `src/hooks/use-highlighted-code.ts`, `src/hooks/use-mobile.ts`, `src/lib/highlighter.tsx`
and `src/styles/shadcn-utilities.css` come from [shadcn/ui](https://ui.shadcn.com) (style `ui-sdk-nova`,
CLI 4.24.1). They are source code to build on, not a dependency.

- Do not import them from an app. A component in `src/components`, `src/primitives`, `src/shell` or
  `src/chat` wraps them, sets AiDEX defaults and is what the package exports.
- They keep the upstream formatting, so a new upstream version is easy to compare.
- They are styled with Tailwind classes that read the `--aidex-*` tokens through `src/styles/shadcn.css`.

## Local changes

- Control, row, badge and key hint heights use `--aidex-control-*`, `--aidex-row-*`,
  `--aidex-badge-height` and `--aidex-kbd-height`, so they follow the density setting. Avatars, media and
  icons keep a fixed size.
- Text links use `text-link` instead of `text-primary`, which is too light for text in the light theme, and
  `trace.tsx` and `attachment.tsx` show their dimmed text at full strength.
- Filled accent controls turn lighter on hover (`bg-primary-hover`) instead of see-through, which kept
  too little contrast on dark surfaces.
- Tinted destructive surfaces use the same 10% fill (15% on hover) in both themes for the same reason.
- `button.tsx` reports an error that a press handler throws, or that its promise rejects with, to the page.
  UI SDK keeps it in the button's state, where nobody would see it.
- `highlighter.tsx` knows more languages, uses the GitHub themes whose colors all reach 4.5:1, and looks
  names up with `Object.hasOwn`. It stays on the JavaScript regular expression engine: the Oniguruma engine needs
  WebAssembly, which the app's content security policy blocks.

`sidebar.tsx` is unchanged in behavior: its `SidebarProvider` writes a cookie and binds Ctrl/Cmd+B. The app
shell stores its layout and owns that shortcut itself, so `src/shell/ShellSidebar.tsx` gives the parts their
context without the provider; `SidebarContext` is exported for that.

## Adding or updating a component

Run the CLI from `packages/ui`, then apply the changes above. `vendor.test.ts` fails on a fixed control
height or a blocked import, and `../../tokens/contrast.test.ts` on a text color that is hard to read.

```sh
bunx shadcn@4.24.1 add <component>
```

## License

MIT License

Copyright (c) 2023 shadcn

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
