<p align="center">
  <img src="assets/banner.jpg" alt="poe2-mcp — Rust MCP Server for Path of Exile 2" width="100%" />
</p>

# poe2-mcp

[![CI](https://github.com/Driics/poe2-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/Driics/poe2-mcp/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Driics/poe2-mcp)](https://github.com/Driics/poe2-mcp/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

*English version: [README.md](README.md).*

Быстрый кроссплатформенный локальный MCP-сервер на Rust (`rmcp` + `tokio`) для **Path of Exile 2**.

## Инструменты (23 Tools)

- **`audit_build`** — автоматический аудит билда с учётом фазы (`campaign`/`endgame`): конфликты саппортов (`Brutality`), капы стихийных резистов и Chaos Resist, CI/ES-совместимая проверка ХП, белые/устаревшие слоты, скорость бега на сапогах, чармы и уровни камней.
- **`diff_builds`** — сравнение двух билдов (`before` vs `after`): дельты статов, дифф модов внутри слота (рекрафт), изменения скиллов/саппортов и расшифрованные названия добавленных/убранных нод дерева.
- **`decode_pob2`** — мгновенно (без браузера) скачивает и декодирует `pobb.in/<id>`, сырой код PoB 2 или последний локальный `.xml` билд (с учётом `activeItemSet`/`activeSpec`/`activeSkillSet`).
- **`read_clipboard_item`** — читает буфер обмена (`Ctrl+C` в игре), парсит DPS/защиту/суммы модов и сравнивает с надетым слотом из PoB 2 с предупреждениями о поломке капов.
- **`simulate_upgrade`** — симулирует примерку вещи (`Ctrl+C` или текст) на PoB2 билд: считает проекцию Total DPS, Life/ES, EHP (с учётом капа резистов 75%), дельту скорости бега и вердикт (`clear_upgrade` / `sidegrade` / `downgrade`).
- **`craft_advisor`** — строит пошаговый план докрафта базы (`Ctrl+C` и `Ctrl+Alt+C` с точными префиксами/суффиксами и % идеальности роллов) с актуальными ценами валют.
- **`validate_craft_plan`** — детерминированный валидатор крафта PoE 2: блокирует галлюцинации из PoE 1 (Alt-спам, Scouring, Crafting Bench, Metacrafting, Harvest, Fossils) и проверяет `Corrupted`/редкость/забитые префиксы-суффиксы и риски оменов.
- **`price_check_clipboard`** — читает буфер обмена (`Ctrl+C` по валюте, руне, эссенции, фрагменту) и проверяет курс на `poe.ninja` (включая RU→EN перевод).
- **`search_trade`** — поиск апгрейдов через официальный Trade2 API (`pathofexile.com/api/trade2`) с rate-limiter, фильтрами по DPS/защите/ХП/резистам/цене и готовой ссылкой на трейд.
- **`price_check_rare`** — автоматическая оценка редкой вещи из буфера обмена (`Ctrl+C`) или текста через Trade2 API (ослабляет роллы на 15% и возвращает похожие лоты).
- **`resolve_passive_tree`** — кеширует локальный `tree.json` из PoB 2, расшифровывает взятые Notables/Keystones и ищет через BFS ближайшие Jewel Sockets и узлы по запросу (не заходя в чужие Возвышения).
- **`parse_item`** — парсит скопированную вещь (RU/EN) и предметы из PoB XML: `pDPS`/`eDPS`/`chaosDPS`/`totalDPS`, защиту (`Armour`/`Evasion`/`ES`/`Block`/`Spirit`) и сводку модов.
- **`read_client_log`** / **`session_stats`** / **`farming_stats`** — читает локальный `Client.txt`, собирает сводку сессии и метрики фарма (карты/час, среднее время зоны, % времени в убежище, смерти по забегам).
- **`audit_waystone`** — проверка скопированного Waystone/карты (`Ctrl+C`, EN/RU) на смертельные моды и комбо, DPS-брики под билд и оценку `juice_score` / `risk_reward`.
- **`campaign_bonuses`** — чек-лист всех перманентных бонусов кампании PoE 2 (очки пассивок, Spirit, Life, резисты, Venom Draught) с проверкой посещённых зон по `Client.txt`.
- **`record_snapshot`** / **`get_progress_history`** — сохраняет снапшоты билда и фарм-сессий в локальную SQLite БД и считает тренды роста DPS/Life/ES/EHP и статистику фарма.
- **`export_dashboard`** — генерирует автономный тёмно-золотой HTML-дашборд билда (статы, полоски резистов, аудит, шмот, скиллы и SQLite-история).
- **`compare_meta_builds`** — сравнение билда с метой `poe.ninja` и генерация прямой отфильтрованной ссылки.
- **`fetch_economy`** — кешированный (5 мин) запрос публичного API экономики `poe.ninja`.
- **`fetch_ggg_character`** — получает живые данные персонажа через официальный GGG OAuth 2.1 API (`POE_OAUTH_TOKEN`).

## MCP Resources и Prompts

- **Resources:** `poe2://build/latest`, `poe2://session/current`, `poe2://economy/currency`, `poe2://history/progress`
- **Prompts:** `audit_my_build`, `evaluate_clipboard_upgrade`, `plan_next_passives`, `check_waystone_safety`

## Примеры запросов к ИИ-ассистенту

- *«Сделай аудит моего последнего PoB2 билда и назови топ-5 дешёвых апгрейдов»* → `audit_build` + `decode_pob2`
- *«Я скопировал эти сапоги через `Ctrl+Alt+C` — они лучше текущих? Как безопасно их докрафтить?»* → `simulate_upgrade` + `craft_advisor` + `validate_craft_plan`
- *«Проверь скопированный Waystone / Precursor Tablet — не убьёт ли он мой билд?»* → `audit_waystone`
- *«Оцени редкий лук в буфере обмена и найди вариант получше до 25 Exalted»* → `price_check_rare` + `search_trade`
- *«Куда вложить следующие 6 очков пассивок и какой лучший Anoint на амулет под Lightning?»* → `resolve_passive_tree`
- *«Покажи статистику фарма за сессию, сохрани снапшот и выгрузи HTML-дашборд»* → `farming_stats` + `record_snapshot` + `export_dashboard`
- *«Какие постоянные бонусы кампании (Spirit / Passive Books) я мог пропустить?»* → `campaign_bonuses`

## Быстрый старт

Скачай готовый бинарник из [GitHub Releases](https://github.com/Driics/poe2-mcp/releases) или собери из исходников (`cargo build --release`).

```powershell
# Проверка окружения (PoB2, tree.json, Client.txt, буфер обмена, env)
poe2-mcp doctor

# Генерация или автозапись конфига MCP-клиента (antigravity | claude | cursor)
poe2-mcp init --client antigravity
poe2-mcp init --client antigravity --write
```

### Переменные окружения (опционально)

- `POB2_BUILDS_DIR` — папка с `.xml` билдами Path of Building 2.
- `POB2_TREE_JSON` — явный путь к `tree.json` из Path of Building 2.
- `POE2_CLIENT_LOG` — путь к `Client.txt` клиента Path of Exile 2.
- `POE2_LEAGUE` — явная лига для `poe.ninja` и Trade2 (если не задана — определяется автоматически с `poe.ninja`).
- `POE2_CHARACTER` — имя персонажа по умолчанию для `fetch_ggg_character`.
- `POE_OAUTH_TOKEN` — токен GGG OAuth 2.1 (`scope: account:characters`).
- `POE_SESSION_ID` — опциональная cookie `POESESSID` для официального Trade2 API.
- `RUST_LOG` — уровень логов в `stderr` (по умолчанию `info`).

## Разработка и проверка

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```
