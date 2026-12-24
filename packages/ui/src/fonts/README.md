# Bundled fonts

| Family | Files | Source | License |
| --- | --- | --- | --- |
| Inter | `inter/` | `@fontsource-variable/inter` 5.3.2 (`opsz` upright, `wght` italic) | SIL OFL 1.1, `inter/LICENSE.txt` |
| JetBrains Mono | `jetbrains-mono/` | `@fontsource-variable/jetbrains-mono` 5.3.1 | SIL OFL 1.1, `jetbrains-mono/LICENSE.txt` |

The files are unchanged copies, split by script so only the parts a page needs are read. `fonts.css`
declares them and `../styles.css` imports it. Do not use `next/font/google` or a font URL: the app has to
work offline and its content security policy blocks remote fonts.

JetBrains Mono is split the way Google Fonts splits it, which leaves out box drawing characters. Those come
from the next font in `--aidex-font-mono`.
