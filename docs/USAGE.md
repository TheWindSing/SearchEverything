# Using Search Everything

Type in the box at the top. Results appear as you type. Click a result to see details on the right; double-click to open it.

![](screenshots/01-search.png)

## Search syntax

Click any example in *Help → Search syntax* to try it.

| Type | Meaning | Example |
|---|---|---|
| space | AND: every word must match | `report 2024` |
| `a\|b` | OR: either word | `jpg\|png` |
| `-x` | NOT: exclude a word | `report -draft` |
| `"a b"` | exact phrase | `"annual report"` |
| `*` `?` | wildcards | `*.docx` |
| `ext:` | extensions | `ext:jpg;png;gif` |
| `size:` | file size | `size:>10mb` |
| `dm:` | date modified | `dm:thisweek` |
| `path:` | match the full path | `path:thesis` |
| `dir:` `file:` | folders only / files only | `dir: backup` |
| `cloud:` `local:` | cloud drives only / this PC only | `cloud: pptx` |
| `src:` | one cloud service | `src:google budget` |
| `regex:` | regular expression | `regex:^IMG_\d+` |
| `content:` | search inside files (txt, code, docx, xlsx, pptx) | `content:invoice ext:docx` |

![](screenshots/04-search-syntax.png)

## Buttons next to the search box

`Aa` match case (Ctrl+I) · `ab` whole word (Ctrl+B) · `\` match path (Ctrl+U) · `.*` regular expression (Ctrl+R)

## Filters

The chips under the search box limit results to audio, compressed, documents, executables, folders, pictures, video, cloud drives only or this PC only.

![](screenshots/03-filters.png)

## Dashboard and colours

Every file type has its own colour in the list, the filters and the dashboard. Open the dashboard with its tab or Ctrl+D (Cmd+D on a Mac). Click a type to list its files.

![](screenshots/07-dashboard.png)

## AI search (Windows, optional)

Click **AI** in the search box (Ctrl+J) and describe the file. Setup and limits: [AI-SEARCH.md](AI-SEARCH.md).

## Tabs

`+` or Ctrl+T opens a new search tab; Ctrl+Shift+W closes it. Tabs and their searches are restored the next time you start.

## Details pane

Shows the selected file's size, date, location and source (This PC, Google Drive, OneDrive, Dropbox), and buttons **Open**, **Show in folder**, **Copy path**, **Properties**. Click **Hide ›** to hide it and the slim **‹** handle at the right edge to bring it back (Alt+P also toggles it).

## Text size and zoom

* *View → Text Size → Larger / Smaller / Normal* (10 % steps, 60–220 %), or *Options → View*, or **Ctrl+Shift+=**, **Ctrl+Shift+-**, **Ctrl+Shift+0**. It scales the list, headers, details, menus and dialogs.
* *View → Zoom* scales the whole window (Ctrl++ / Ctrl+-).

## Dark mode

*View → Theme*, or *Options → View*.

![](screenshots/02-dark-mode.png)

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+Alt+Space | show / hide the window from anywhere |
| Ctrl+F | focus the search box |
| Esc | close dialog → clear search → hide window |
| Enter | open the selected result |
| F5 | refresh results |
| Ctrl+F5 | re-scan now |
| Ctrl+T / Ctrl+Shift+W | new tab / close tab |
| Alt+P | show / hide details pane |
| Alt+1 / Alt+2 / Alt+3 | small / medium / large window |
| F1 | list of shortcuts |

## Options

![](screenshots/05-options.png)

* **General:** tray icon, close/minimise to tray, global hotkey, start with Windows, daily check for a new version.
* **Search:** defaults for case, word, path and regex.
* **View:** status bar, filter chips, details pane, text size, theme.
* **Indexes:** automatic re-scan of non-NTFS drives, pause while the PC is busy, free the index from memory while hidden, force a full rebuild.
* **Cloud drives:** sign in to Google Drive, OneDrive and Dropbox ([CLOUD-SETUP.md](CLOUD-SETUP.md)).
