# FILES_FOR_CORRECT.md

Файлы, которые нужно привести к чеклисту
(https://gist.github.com/AgnimaGocran/5308c63421430a140c7465e973e38537).
Замеры: ветка `agent/sidebar-sessions` + несмёрженные правки, 2026-12-06.
Строки — `wc -l`. Число в скобках после пути — столько строк в файле сейчас.

Всего `.rs`: 177 файлов, 156 903 строки. Лимит чеклиста превышают 133 файла.
Тестовый файл здесь — путь `tests.rs`, `tests/…` или `…_tests.rs`.

## 1. Тестовые файлы длиннее 500 строк (п. 3) — 5 файлов

Разрезать по темам на файлы до 500 строк (`tests/<тема>.rs`).

- `src/app/tests.rs` (4783)
- `src/ui/project/tests.rs` (2937)
- `src/ui/chrome/tests.rs` (1206)
- `crates/terminal-core/src/tests.rs` (817)
- `crates/terminal-core/tests/session.rs` (663)

## 2. Тесты внутри производственных файлов (п. 2) — 96 файлов

В 96 файлах с кодом лежит `#[cfg(test)]`-модуль (оценочно 50–55 тыс. строк).
Вынести в `<модуль>/tests.rs` того же модуля (образец — `src/ui/project/tests.rs`),
потом разрезать по п. 1. Список совпадает с пунктами 3 и 4, где помечено «+тесты».

## 3. Производственные файлы от 1000 строк (п. 1) — 43 файла

Разделить по типам: один файл — один основной публичный тип, имя файла = имя типа.
«+тесты» — в файле есть и встроенный тестовый модуль (сначала п. 2).

- `src/app/projects.rs` (10008, +тесты)
- `src/runtime/agents.rs` (6782, +тесты)
- `crates/neptune-model/src/controller.rs` (5383, +тесты) — `Controller::dispatch` одна функция на 1154 строки
- `src/ui/pull_request.rs` (4479, +тесты)
- `src/app/explorer.rs` (3386, +тесты)
- `src/ui/markup.rs` (3319, +тесты)
- `src/persistence/workspace_state.rs` (3058, +тесты)
- `src/ui/chat.rs` (2973, +тесты)
- `src/runtime/agent_mcp.rs` (2928, +тесты)
- `src/app/pull_request.rs` (2865, +тесты) — `capture_pull_request_native` 807 строк
- `src/runtime/project_lead.rs` (2826, +тесты)
- `src/runtime/project_store.rs` (2558, +тесты)
- `src/ui/workspace.rs` (2378, +тесты)
- `src/runtime/pull_request.rs` (2098, +тесты)
- `src/app/mod.rs` (2094) — `window_ui` 735 строк
- `src/ui/project.rs` (2054, +тесты)
- `src/runtime/browser.rs` (2007, +тесты)
- `src/app/windows.rs` (1974, +тесты)
- `src/ui/explorer.rs` (1961, +тесты)
- `src/ui/palette.rs` (1813, +тесты) — `PaletteView::commands` 797 строк
- `crates/neptune-model/src/workspace.rs` (1765)
- `src/ui/preferences.rs` (1655, +тесты)
- `src/runtime/project_lead/codex.rs` (1537, +тесты)
- `src/ui/theme_browser.rs` (1485, +тесты)
- `src/projects/context.rs` (1416, +тесты)
- `crates/terminal-core/src/input.rs` (1386, +тесты)
- `src/ui/controls.rs` (1376, +тесты)
- `src/config.rs` (1322, +тесты)
- `src/app/coordinator.rs` (1264)
- `crates/neptune-model/src/project.rs` (1263, +тесты)
- `src/runtime/project_lead/claude.rs` (1249, +тесты)
- `src/app/worktrees.rs` (1235, +тесты)
- `src/terminal_view/links.rs` (1195, +тесты)
- `src/runtime/updates.rs` (1168, +тесты)
- `src/terminal_view/cache.rs` (1143, +тесты)
- `crates/neptune-model/src/layout.rs` (1115, +тесты)
- `src/ui/changes.rs` (1112, +тесты)
- `src/ui/dialogs.rs` (1088, +тесты)
- `src/app/attachments.rs` (1074, +тесты)
- `src/ui/chrome/rows.rs` (1047)
- `src/app/delegation.rs` (1043, +тесты)

## 4. Производственные файлы 251–999 строк (п. 1) — 85 файлов

Вынести тесты (где есть), затем разделить по типам до 250 строк.

`src/ui/browser.rs` (999), `src/ui/panel.rs` (997), `src/platform/fonts.rs` (989),
`src/runtime/worktrees.rs` (985), `src/icons.rs` (976) — `icons::paint` 598 строк,
`crates/neptune-model/src/agent.rs` (959), `src/runtime/usage/probes.rs` (926),
`src/ui/project/details.rs` (921), `src/projects/subscription.rs` (910),
`src/ui/image_preview.rs` (889), `crates/browser-host/src/main.rs` (887),
`src/agent_activity.rs` (870), `src/projects/prompt.rs` (866), `src/app/git.rs` (850),
`src/ui/helpers.rs` (829), `src/keybindings.rs` (825), `src/ui/usage.rs` (803),
`src/runtime/sessions.rs` (750), `src/runtime/pull_requests.rs` (736),
`src/ui/theme_editor.rs` (721), `src/theme_catalog.rs` (718),
`crates/terminal-core/src/session.rs` (714), `src/app/image_preview.rs` (707),
`src/ui/notifications.rs` (706), `src/runtime/ports.rs` (706), `src/app/closing.rs` (697),
`src/app/input.rs` (693), `src/ui/worktrees.rs` (675), `src/platform/shells.rs` (667),
`src/app/hints.rs` (667), `crates/browser-host/src/tools.rs` (663),
`src/projects/inbox.rs` (660), `src/projects/transcript.rs` (659), `src/app/changes.rs` (656),
`crates/neptune-model/src/window.rs` (641), `src/platform/browser_import/mod.rs` (625),
`src/platform/editor.rs` (603), `crates/browser-host/src/handlers.rs` (574), `src/theme.rs` (562),
`src/runtime/persistence.rs` (553), `src/projects/registry.rs` (543),
`src/platform/file_drag.rs` (533), `src/app/directory.rs` (523),
`src/platform/browser_import/discovery.rs` (515), `src/input.rs` (514),
`src/ui/project/settings.rs` (499), `src/ui/chrome/toolbar.rs` (491), `src/app/panel.rs` (482),
`src/platform/browser_import/chromium.rs` (462), `src/runtime/project_store/context.rs` (452),
`crates/terminal-core/src/runtime/mod.rs` (446), `src/ui/project/creation.rs` (440),
`src/terminal_view/hints.rs` (430), `src/ui/mod.rs` (414),
`crates/terminal-core/src/shell_integration/mod.rs` (413), `src/platform/ports.rs` (410),
`crates/terminal-core/src/engine.rs` (391), `src/ui/updates.rs` (388),
`crates/terminal-core/src/notifications.rs` (387), `src/ui/chrome/list.rs` (384),
`src/platform/files.rs` (377), `src/main.rs` (373), `src/platform/notifications.rs` (369),
`src/bin/neptune-inspect.rs` (366), `src/runtime/usage.rs` (360), `src/ui/agents.rs` (358),
`src/ui/attached.rs` (350), `crates/terminal-core/src/search.rs` (337),
`src/runtime/browser/input.rs` (336), `src/app/attached.rs` (324),
`src/platform/browser_import/keyring.rs` (322), `src/app/browser.rs` (322),
`crates/terminal-core/src/view.rs` (321), `crates/terminal-core/src/platform/processes.rs` (318),
`src/projects/settings.rs` (317), `src/platform/updates.rs` (314),
`src/terminal_view/paint.rs` (308), `src/runtime/browser/protocol.rs` (308),
`crates/terminal-core/src/runtime/state.rs` (303), `src/ui/chrome/menus.rs` (285),
`src/ui/chrome/sidebar.rs` (284), `src/ui/ports.rs` (273), `src/platform/keyboard.rs` (273),
`src/runtime/browser/pick.rs` (269), `src/app/ssh.rs` (259) — весь файл тестовый
(`#[cfg(all(test, unix))]`), переименовать в тестовый, `src/ui/explorer/selection.rs` (255).

## 5. Имя файла не совпадает ни с одним публичным типом (п. 4) — 64 файла

Список получен скриптом: `snake_case(тип) != имя файла`.

`crates/browser-host/src/mac.rs`, `crates/neptune-model/src/agent.rs`,
`crates/terminal-core/src/error.rs`, `crates/terminal-core/src/input.rs`,
`crates/terminal-core/src/search.rs`, `crates/terminal-core/src/session.rs`,
`crates/terminal-core/src/view.rs`, `src/agent_activity.rs`, `src/icons.rs`, `src/input.rs`,
`src/persistence/workspace_state.rs`, `src/platform/clipboard.rs`, `src/platform/files.rs`,
`src/platform/links.rs`, `src/platform/notifications.rs`, `src/platform/ports.rs`,
`src/platform/shells.rs`, `src/platform/window.rs`, `src/projects/context.rs`,
`src/projects/prompt.rs`, `src/projects/schedule.rs`, `src/runtime/agents.rs`,
`src/runtime/browser/protocol.rs`, `src/runtime/persistence.rs`, `src/runtime/project_lead.rs`,
`src/runtime/project_store.rs`, `src/runtime/project_store/context.rs`,
`src/runtime/pull_request.rs`, `src/runtime/pull_requests.rs`, `src/runtime/sessions.rs`,
`src/terminal_theme.rs`, `src/terminal_view/geometry.rs`, `src/terminal_view/hints.rs`,
`src/terminal_view/links.rs`, `src/terminal_view/paint.rs`, `src/theme.rs`, `src/ui/agents.rs`,
`src/ui/attached.rs`, `src/ui/browser.rs`, `src/ui/changes.rs`, `src/ui/chrome/drag.rs`,
`src/ui/controls.rs`, `src/ui/explorer.rs`, `src/ui/helpers.rs`, `src/ui/image_preview.rs`,
`src/ui/markup.rs`, `src/ui/notifications.rs`, `src/ui/palette.rs`, `src/ui/panel.rs`,
`src/ui/ports.rs`, `src/ui/preferences.rs`, `src/ui/pull_request.rs`, `src/ui/theme_browser.rs`,
`src/ui/workspace.rs`, `src/ui/worktrees.rs`.

## 6. Несколько основных публичных типов в одном файле (п. 5)

Число — сколько в файле `pub struct` / `pub enum`.

`src/runtime/pull_request.rs` 23, `src/ui/project.rs` 21,
`crates/terminal-core/src/view.rs` 18, `crates/neptune-model/src/workspace.rs` 14,
`src/ui/pull_request.rs` 13, `src/persistence/workspace_state.rs` 13, `src/ui/explorer.rs` 12,
`src/runtime/agents.rs` 11, `src/projects/context.rs` 11, `crates/terminal-core/src/input.rs` 11,
`src/ui/changes.rs` 10, `src/runtime/project_lead.rs` 10, `src/projects/subscription.rs` 10,
`src/projects/transcript.rs` 8, `src/projects/inbox.rs` 8, `src/ui/markup.rs` 7,
`src/runtime/updates.rs` 7, `src/runtime/browser/protocol.rs` 7, `crates/terminal-core/src/session.rs` 7,
и ещё 22 файла с 3–6 типами.

## 7. Структура модулей (п. 6, 12)

- Папка с одним файлом: `src/ui/explorer/` (`selection.rs`), `src/runtime/usage/` (`probes.rs`),
  `src/runtime/project_store/` (`context.rs`), `crates/terminal-core/src/shell_integration/`
  (один `mod.rs`).
- «Мусорный» `src/ui/helpers.rs` (829): `LinkedPullRequest`, `PullRequestChips`, `SpawnedChip` — разнести
  по доменам (`ui/pull_request/…`, `ui/worktrees/…`).
- `src/app/ssh.rs` — тестовый код в производственном имени файла.

## 8. `unwrap()` / `expect()` / `unsafe` / запрещённые атрибуты (п. 13–16, 31)

Вне тестового кода: 29 `unwrap()`, 4 `expect()`, 40 `unsafe`.

`unwrap()`: `src/runtime/project_lead.rs` 22, `crates/terminal-core/src/shell_integration/mod.rs` 2,
`crates/terminal-core/src/session.rs` 2, `src/platform/notifications.rs` 1, `src/app/hints.rs` 1,
`crates/terminal-core/examples/resize_probe.rs` 1.
`expect()`: `src/ui/markup.rs` 2, `src/keybindings.rs` 1, `crates/browser-host/src/mac.rs` 1.
`unsafe` вне crate-обёрток: `src/platform/keyboard.rs` 5, `src/runtime/browser.rs` 4,
`src/platform/browser_import/discovery.rs` 2, `src/platform/host_env.rs` 2,
`src/runtime/browser/input.rs` 1, `src/platform/file_drag.rs` 1, `src/main.rs` 1.
`unsafe` внутри крейтов: `crates/browser-host/src/mac.rs` 12 (+`windows.rs` 1, `main.rs` 1,
`handlers.rs` 1), `crates/terminal-core/src/platform/processes.rs` 6, `platform/mod.rs` 3.
`#[allow(dead_code)]`: `crates/browser-host/src/main.rs`.
`#[allow(unused_mut)]`: `src/platform/file_drag.rs`.
`#[allow(clippy::too_many_arguments)]`: `src/ui/pull_request.rs` 3, `src/ui/project/settings.rs`,
`src/ui/preferences.rs`, `src/ui/markup.rs`, `src/terminal_view/paint.rs`,
`src/platform/notifications.rs`, `src/app/delegation.rs`.
Выключенный тест: `crates/neptune-model/src/controller.rs` —
`a_pinned_tab_holds_every_other_tab_of_its_folder` без `#[test]` (второй `#[test]` стоит после него).

## 9. Отступы (п. 21) — все 177 файлов

Отступы — 4 пробела, табуляций нет ни в одном файле. Перевод на табы — отдельный
механический коммит по всему репозиторию.

## 10. Файлы, которых нет (п. 22, 23, 25)

- `.editorconfig`
- `rustfmt.toml`
- `mise.toml` (`mise dev`, `mise build`, `mise start`)

## 11. Скрипты (п. 34)

`.sh`: `scripts/package-common.sh`, `scripts/package-linux.sh`, `scripts/package-macos.sh`,
`scripts/sign-macos.sh` (у каждого есть двойник `.py`),
`src/app/ssh-bootstrap.sh`, `src/platform/ports-probe.sh`, `src/runtime/agent-remote.sh`
(встроенные ресурсы, выполняются на удалённой стороне),
`.agents/skills/*/scripts/*.sh` — 3 шт.
`.py`: 30 файлов в `scripts/`, 7462 строки (включая `test_*.py`).

## 12. Платформенные ветвления вне `platform/` (п. 20)

`#[cfg(target_os…)]` в неплатформенном коде: `src/keybindings.rs` 10, `src/runtime/browser.rs` 8,
`src/main.rs` 8, `src/runtime/updates.rs` 5, `src/runtime/usage/probes.rs` 4.

## 13. Состояние в одном объекте (п. 10, 18)

`App`: 21 `impl App` в 19 файлах `src/app/`, около 626 методов.
`Controller::dispatch` — 1154 строки.

## 14. Функции от 150 строк — 137 штук (п. 10)

Крупнейшие: `crates/neptune-model/src/controller.rs` `dispatch` 1154,
`src/app/pull_request.rs` `capture_pull_request_native` 807, `src/ui/palette.rs` `commands` 797,
`src/app/mod.rs` `window_ui` 735, `src/app/coordinator.rs` (обработчик действий) 696,
`src/icons.rs` `paint` 598, `src/app/projects.rs` `poll_project` 367,
`src/ui/workspace.rs` `draw_pane` 431, `src/ui/chat.rs` `transcript` 412.

## 15. Магические числа (п. 30)

2812 литералов вида `12.0` в `src/ui` вне `const` — свернуть в токены `theme.rs`.

## 16. Не проверено (нужны сеть / отдельный прогон)

- Свежесть зависимостей (п. 27, 29): в workspace — `rusqlite`, `aes`, `cbc`, `pbkdf2`, `sha1`
  (п. 28 предпочитает SeaORM/Sqlx для баз данных; здесь `rusqlite` читает cookie-базу Chromium).
- Предупреждения компилятора и линтера по всему workspace (п. 26): локально видны только
  предупреждения тестовой сборки `neptune-model` (пункт 8, выключенный тест).
- Сокращения в именах (п. 32), лишние комментарии (п. 35), дубляжи алгоритмов (п. 36):
  точных повторов 12-строчными блоками между файлами не найдено (1 совпадение).

## Порядок конвертации скриптов (фаза 1, продолжение)

1. `release.py` + `test_release.py` → `xtask release {prepare,validate,manifest,stage}`.
   Тесты подменяют `gh`/`subprocess` моками — в Rust нужен trait-раннер команд (`CommandRunner`)
   с фейковой реализацией в тестах. Тесты переносятся 1:1: `test_semver_classification_and_names`,
   `test_prepare_validate_and_single_notes_source`, `test_incomplete_release_cannot_generate_manifest`,
   `test_signed_manifest_and_checksums_match_exact_final_bytes` (openssl ED25519 в тесте),
   `test_published_release_rerun_never_mutates_public_assets`, `test_release_lookup_errors_fail_closed`,
   `test_upload_failure_remains_a_private_draft`, `test_completed_draft_gets_changelog_notes_only_after_all_uploads`,
   `test_draft_lookup_paginates_and_rejects_ambiguous_tags`, `test_existing_private_draft_replaces_stale_assets_without_publishing`.
   Тесты про `correct_release_notes` и `package-linux` переносятся вместе с их модулями.
   JSON-манифест: ключи по алфавиту (serde_json Map = BTreeMap), компактные разделители,
   `\n` в конце; подпись и DER-заголовок `302a300506032b6570032100` через `openssl` subprocess,
   как в питоне. Дата секции changelog — проверять валидность ISO-даты (учитывать февраль/високосные).
2. После зелёных тестов — переключить `release.yml` (5 вызовов) и
   `python3 -m unittest discover -s scripts -p test_release.py` → `cargo test -p xtask`.
3. `correct_release_notes.py` (258) → `xtask release-notes …`, портируются его тесты из того же файла.
4. `package-linux.py` (CI) → `xtask package-linux`; удалить `.sh`-двойники
   (`package-common.sh`, `package-linux.sh`, `package-macos.sh`, `sign-macos.sh`).
5. `native-harness.py` (CI xvfb) → `xtask native-harness`.
6. Харнессы агентов: `verify-project` (870), `native-workspace-windows` (797),
   `verify-agent-activity` (516), `verify-agent-delegation` (478), `native-smoke` (432),
   `inspect-regression` (377), `verify-agent-attachments` (332), `ui-regression` (272),
   `measure-*`, остальные `verify-agent-*`, `verify-pull-request-status`.
7. Обновить `scripts/AGENTS.md` и `docs/releases.md` на новые вызовы после каждого шага.

## Происхождение

Оригинал — `zevem/neptune`, `main` = `a5c753a`. Там те же файлы: `src/app/projects.rs`
412 385 байт, `src/runtime/agents.rs` 287 462, `crates/neptune-model/src/controller.rs` 188 766,
`src/app/tests.rs` 218 329, `src/ui/chrome.rs` 127 724 (один файл; на этой ветке разбит на
`src/ui/chrome/`); 139 из 187 `.rs` оригинала больше 9 КБ.
На ветке `agent/sidebar-sessions` 30 коммитов (+3492/−1162); выросли:
`crates/neptune-model/src/controller.rs` 4589 → 5383, `crates/neptune-model/src/workspace.rs`
1349 → 1765, `src/ui/chrome/rows.rs` 765 → 1047, `src/persistence/workspace_state.rs` 2839 → 3058,
`src/ui/chrome/tests.rs` 990 → 1206.

## Состояние дерева на момент списка

13 изменённых файлов не закоммичены (правка порядка вкладок сайдбара):
`crates/neptune-model/src/controller.rs`, `crates/neptune-model/src/workspace.rs`, `docs/usage.md`,
`src/app/tests.rs`, `src/persistence/workspace_state.rs`, `src/ui/chrome/menus.rs`,
`src/ui/chrome/tests.rs` — от этой правки; `src/main.rs`, `src/platform/host_env.rs`,
`src/runtime/mod.rs`, `src/runtime/single_instance.rs`, `src/ui/chrome/drag.rs`,
`src/ui/chrome/toolbar.rs`, `src/ui/preferences.rs` — изменены раньше.
