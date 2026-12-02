# GitHub Workspace Plugin for Fern (`com.fern.github-workspace`)

Полноценный двусторонний GitHub-плагин для разработчиков на TypeScript + JSX (`@fern/sdk`).

## Возможности

- **Сайдбар-панель с `SegmentedTabs`**:
  - `Assigned Issues` — открытые Issues, назначенные на вас
  - `Review Requests` — открытые PR, ожидающие вашего ревью
  - `My PRs` — ваши открытые Pull Requests
  - `Notifications` — непрочитанные уведомления GitHub (с пометкой прочитанным по одному и «Mark All Read»)
- **Двусторонний синк с задачами Fern**:
  - **Репозитории → списки** (`fern.lists`) с автоматическим подбором цвета и мета-связью (`fern.meta("list", id, "github", ...)`)
  - **GitHub Labels → теги** (`fern.tags`) с сохранением ваших личных тегов Fern и опциональным префиксом
  - **Markdown чекбоксы `- [ ]` / `- [x]` → нативный `checklist` задачи** (игнорирует блоки кода ` ``` ` и HTML-комментарии)
  - **Чистое описание задачи**: вся служебная связь хранится в `fern.meta("task", id, "github", ...)`, без мусора в заметках
  - **Закрытие задачи (`task.completed`) → автозакрытие Issue на GitHub** (Pull Requests никогда не закрываются случайно) с опциональным подтверждением и закрывающим комментарием через `beforeTaskComplete`
  - **Опциональный реопен (`task.reopened`) → переоткрытие Issue на GitHub**
  - **Фоновый синк** через `fern.timers.setInterval` с `ETag` (`If-None-Match`), так что ответы `304 Not Modified` не расходуют лимит GitHub API
- **Просмотр и действия внутри Fern**:
  - Нативный рендер описаний и комментариев через `<Markdown>`
  - Статус **CI-чеков** (GitHub Actions Check Runs + legacy Commit Statuses) и статистика диффа для PR
  - Быстрое комментирование через `openModalView` (с просмотром последних комментариев и опцией закрыть Issue после комментария)
  - Кнопка **«To Today»** (создаёт/обновляет связанную задачу и планирует её на сегодня)
  - Провайдер поиска в Command Search (`gh:`) и команды (`GitHub: Sync Workspace Now`, `GitHub: Sign in with OAuth 2.0`)
- **Безопасная авторизация**:
  - **Fine-Grained PAT** (`type: "secret"`, заголовок `Authorization: Bearer ${secret:token}` в Rust-хосте; JS никогда не получает сырой токен)
  - **OAuth 2.0 Loopback** (`fern.oauth.authorize` с `http://127.0.0.1:18481/callback`, PKCE и автообновлением refresh-токена)

## Сборка, тестирование и установка

```bash
cd plugins/com.fern.github-workspace
npm install
npm run typecheck
npm run build
npm test
```

### Установка в локальный Fern

```bash
# В стандартную директорию данных Fern (%APPDATA%/fern-tasks/plugins/com.fern.github-workspace)
npm run install:fern

# Или в изолированную тестовую директорию:
FERN_DATA_DIR=/tmp/fern-dev npm run install:fern
```

Затем в Fern откройте **Settings → Plugins → Installed**, одобрите разрешения плагина и настройте авторизацию:

1. **Fine-Grained PAT (рекомендуется)**:
   - Создайте токен на GitHub (`Issues: Read & Write`, `Pull requests: Read & Write`, `Commit statuses: Read`, `Checks: Read`, `Notifications: Read & Write` — или Classic PAT со скоупами `repo`, `notifications`, `read:user`).
   - Вставьте токен в поле **Personal Access Token (PAT)** в настройках плагина.
2. **OAuth 2.0 (опционально)**:
   - В настройках GitHub OAuth App / GitHub App укажите callback URL: `http://127.0.0.1:18481/callback`.
   - В настройках плагина выберите `Authentication Mode = OAuth 2.0 (Loopback)`, укажите `OAuth Client ID` (и `OAuth Client Secret` для OAuth App) и нажмите **Sign in with GitHub**.

### Упаковка `.zip` для реестра

```bash
npm run package
```
