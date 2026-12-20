# poe2-mcp

Быстрый локальный MCP-сервер на Rust для Path of Exile 2 (stdio JSON-RPC 2.0).

## Инструменты (Tools)

- **`audit_build`** — автоматический аудит билда (конфликты саппортов вроде `Brutality`, дыры по резистам/ХП/меткости, белые/устаревшие слоты, отсутствие скорости бега на сапогах, синергия Возвышения).
- **`diff_builds`** — сравнение двух билдов (`before` vs `after`): точная дельта по всем статам, заменённые слоты шмота и добавленные/убранные узлы дерева.
- **`decode_pob2`** — мгновенно (без браузера) скачивает и декодирует `pobb.in/<id>`, сырой код PoB 2 или последний локальный `.xml` билд из `POB2_BUILDS_DIR`.
- **`read_clipboard_item`** — читает буфер обмена Windows после `Ctrl+C` по вещи в игре, парсит статы/DPS и может сразу сравнить с надетым слотом из PoB 2 / `pobb.in`.
- **`price_check_clipboard`** — читает буфер обмена (`Ctrl+C` по валюте, руне, эссенции, фрагменту) и проверяет курс на публичном API `poe.ninja`.
- **`resolve_passive_tree`** — подхватывает локальный `tree.json` из Path of Building 2, расшифровывает все взятые крупные узлы (Notables/Keystones) и ищет через BFS кратчайший путь до ближайших ячеек самоцветов и узлов по запросу (`Lightning`, `Bow`, `Accuracy`, `Movement`).
- **`parse_item`** — парсит любую скопированную в игре (`Ctrl+C`) вещь на русском или английском и считает точный `pDPS / eDPS / chaosDPS / totalDPS`, скорость атаки, крит, требования и моды.
- **`read_client_log`** / **`session_stats`** / **`farming_stats`** — читает локальный `Client.txt`, собирает сводку сессии и метрики фарма (карты/час, среднее время зоны, % времени в убежище, смерти по забегам).
- **`search_trade`** — поиск апгрейдов через официальный Trade2 API (`pathofexile.com/api/trade2`) с rate-limiter, фильтрами по DPS/защите/ХП/резистам/цене и готовой ссылкой на трейд.
- **`price_check_rare`** — автоматическая оценка редкой вещи из буфера обмена (`Ctrl+C`) или текста через Trade2 API (ослабляет роллы на 15% и возвращает похожие лоты).
- **`compare_meta_builds`** — сравнение билда (или Возвышения + скилла) с метой `poe.ninja` и генерация прямой отфильтрованной ссылки.
- **`fetch_economy`** — запрашивает публичный API экономики `poe.ninja` для PoE 2 (курсы валют, рун, фрагментов).
- **`fetch_ggg_character`** — получает живые данные персонажа через официальный GGG OAuth 2.1 API (если задан `POE_OAUTH_TOKEN`).

## MCP Resources и Prompts

- **Resources:**
  - `poe2://build/latest` — последний локальный PoB2 билд (JSON)
  - `poe2://session/current` — сводка текущей игровой сессии из `Client.txt` (JSON)
  - `poe2://economy/currency` — кешированный срез экономики `poe.ninja` по валютам (JSON)
- **Prompts:**
  - `audit_my_build` — пошаговый аудит билда и топ-5 приоритетных апгрейдов
  - `evaluate_clipboard_upgrade` — оценка скопированной вещи (`Ctrl+C`) против надетого слота
  - `plan_next_passives` — план распределения следующих N очков пассивок

## Сборка

```powershell
cargo build --release
```

Готовый бинарник: `target/release/poe2-mcp.exe`.

## Подключение в MCP-клиент

Добавь в конфиг MCP-клиента (например, `~/.gemini/config/mcp_config.json`) внутрь `"mcpServers"`:

```json
"poe2": {
  "command": "C:/path/to/poe2-mcp/target/release/poe2-mcp.exe",
  "env": {
    "POE2_CHARACTER": "YourCharacterName",
    "POE2_LEAGUE": "Standard"
  }
}
```

### Переменные окружения (опционально)

- `POB2_BUILDS_DIR` — путь к папке с `.xml` билдами Path of Building 2.
- `POB2_TREE_JSON` — явный путь к `tree.json` из Path of Building 2.
- `POE2_CLIENT_LOG` — путь к `Client.txt` клиента Path of Exile 2.
- `POE2_LEAGUE` — лига по умолчанию для `fetch_economy` и `price_check_clipboard`.
- `POE2_CHARACTER` — имя персонажа по умолчанию для `fetch_ggg_character`.
- `POE_OAUTH_TOKEN` — токен GGG OAuth 2.1 (`scope: account:characters`).
- `POE_SESSION_ID` — опциональная cookie `POESESSID` для официального Trade2 API.
- `RUST_LOG` — уровень структурированных логов в `stderr` (по умолчанию `info`, например `debug` или `poe2_mcp=debug`).

## CLI и диагностика

```powershell
# Проверка найденных путей (PoB2, tree.json, Client.txt, буфер обмена, env)
cargo run -- doctor

# Генерация (или автозапись с --write) конфига для MCP-клиента (antigravity | claude | cursor)
cargo run -- init --client antigravity

# Версия и справка
cargo run -- --version
cargo run -- --help
```

## Разработка и проверка

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```
