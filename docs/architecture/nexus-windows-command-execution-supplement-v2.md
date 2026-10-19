# Nexus Terminal — Windows command execution supplement v2

**Дата согласованной редакции:** 16 октября 2026 года  
**Статус:** основной research-документ для реализации Windows command execution. Заменяет v1; продуктовый код этим документом не изменён.  
**Область:** локальные Windows shell-сессии в существующих Rust/GPUI `nexus-session`, terminal и block-подсистемах.  
**Целевая команда:** два Rust-разработчика с частичным участием QA; отдельная Windows platform-команда не предполагается.

## Changelog v1 → v2

### Решения v1, которые сохранены

1. **Оставить Rust, GPUI, `nexus-session`, `portable-pty` и системный ConPTY.** Это минимально меняет уже существующую архитектуру. Не создавать второй terminal renderer/parser, отдельный batch runner на каждый Enter, PowerShell runspace host или новый async reactor.
2. **Делать A → B двумя независимыми этапами.** Сначала полноценный Classic Terminal; только затем — ограниченный Warp-подобный composer для проверенного PowerShell/PSReadLine. Сбой B не должен блокировать A.
3. **Использовать долгоживущий интерактивный shell.** `Set-Location`, environment, aliases, функции, pipeline, REPL и TUI должны работать в одном процессе и сохранять состояние внутри вкладки.
4. **Оставить одну авторитетную `TerminalSurfaceHandle` на `alacritty_terminal`.** `ProjectionEngine` остаётся наблюдателем семантики, а не вторым VT parser или владельцем терминальной сетки.
5. **Не изменять пользовательские PowerShell profiles и execution policy.** Integration — только session-local; при несовместимости shell остаётся в Classic mode.
6. **Сохранить blocking reader/writer workers и bounded queues.** Не переписывать транспорт на Tokio/IOCP без измеренной необходимости.
7. **Использовать Job Object для управляемого завершения дерева процессов.** Это lifecycle-механизм, не sandbox.
8. **Сохранить ограничения private mode и exit status.** Нельзя выдавать pipeline success/failure за точный exit code внешней программы или обещать отсутствие команды в PSReadLine history без проверенного механизма.

### Решения, которые изменены или уточнены

1. **Минимальная ОС:** вместо общего «Windows 11 24H2+» установить baseline **Windows 11 25H2 x64 или более поздний проверенный общедоступный выпуск**. На дату редакции 26H2 уже доступна в General Availability Channel; 25H2 остаётся разумным минимумом, не требующим немедленного перехода всех пользователей на самый новый выпуск. 24H2 Home/Pro завершила обслуживание 13 октября 2026 года. Windows 11 26H1 имеет особую область поставки для новых устройств и не считается автоматически эквивалентной общей upgrade-матрице. Источник: [Windows 11 release information](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information).
2. **Причина ошибки — не предположение.** Перед изменениями обязателен этап 0 с точным текстом ошибки и диагностикой launch stage. В коде найден реальный Windows-дефект resolver, но это ещё не доказывает, что он вызвал конкретное сообщение пользователя.
3. **Дефект `TerminateProcess` подтверждён именно в закреплённом `portable-pty 0.9.0`.** В `WinChild::do_kill` и `WinChildKiller::kill` проверка результата инвертирована; `WinChild::kill` дополнительно поглощает ошибку. Это не «проверить, если подтвердится», а обязательное исправление патча. Учитывается, что текущий upstream `main` может отличаться от опубликованного crates.io release; нельзя подменять исходник закреплённой версии ссылкой на `main`.
4. **Уточнён ConPTY loader policy.** В `portable-pty 0.9.0` сначала разрешаются функции из `kernel32.dll`, затем библиотека пробует загрузить `conpty.dll` по неполному имени и предпочитает её. Для MVP выбрать inbox Kernel32 API через безопасный доступ к системному модулю и **не загружать произвольный `conpty.dll` из cwd, app directory или PATH**. Поставку собственного `conpty.dll` + `OpenConsole.exe` отложить до отдельного решения и совместимой пары бинарников.
5. **Уточнён lifecycle ownership.** Старый синхронный process-tree kill в `SessionControl::drop` несовместим с supervisor. `Drop` только инициирует cancellation; lifecycle supervisor — единственный владелец решений о завершении job, закрытии master/`HPCON` и финализации. Добавлены ownership table, state machine и rollback после частичного запуска workers.
6. **Удалено утверждение, что PSReadLine line-clear уже решён.** `Set-PSReadLineKeyHandler` документирует клавиши и key chords, но не гарантирует обработку произвольной CSI-последовательности `ESC[99;78~`. Эксклюзивная маршрутизация ввода обязательна, но сама по себе не доказывает отсутствие гонки между завершением foreground/TUI-команды и обработкой prompt markers. Перед включением B отдельный Windows spike должен доказать clean-input invariant или рабочий line-clear transport; иначе B остаётся выключенным, а A выпускается отдельно. Если integration не готова в startup timeout, сессия остаётся Classic до открытия новой вкладки; late upgrade и автоматический replay в MVP не выполняются.
7. **Protocol version и capabilities стали обязательными gate.** Совпадение session ID и наличие OSC A/B сами по себе не включают NativePrompt. Версия протокола, требуемые capabilities, clean prompt и состояние input routing проверяются в parser/projection, UI, submit API и startup automation.
8. **CI должен воспроизводить тот же dependency graph.** Текущий CI вызывает Cargo напрямую, хотя workspace использует generated local patch и target-local lockfile. Подготовка обоих patches, fingerprints и effective lock должна выполняться одинаково в локальных командах, CI и release packaging.
9. **Оценка полного A+B повышена и отделена от commitment.** 16–27 человеко-дней из v1 — только ранняя оценка. Для планирования использовать примерно 20–35 человеко-дней на A+B с обязательными Windows runtime-spikes; A можно выпустить раньше и отдельно.

### Вопросы, которые остаются для отдельных spike/supplement

- Реальная Windows runtime-проверка inbox ConPTY с `flags=0`: PowerShell 7, Windows PowerShell 5.1, cmd, DSR `CSI 6 n`, resize, native TUI и Ctrl+C.
- Прототип PowerShell 7.6 LTS + PSReadLine: prompt/read-line hooks, точный момент C/D, сохранение `$?`, поведение custom prompt/profile и downgrade при потере hooks.
- Job Object под вложенным Job Object, CI runner и корпоративным EDR; при невозможности managed spawn релизный MVP возвращает явную ошибку, а не делает тихий downgrade.
- Проверка точной лицензии/NOTICE materialized `gpui-component 0.5.1` перед публичным release.
- Отдельные supplements для WSL, ARM64, Windows Server/legacy OS, полноценной SSH manager/askpass интеграции и updater/installer.

---

## 1. Итоговое решение

Windows MVP использует существующую архитектуру Nexus: `portable-pty` → системный ConPTY → один reader → `TerminalSurfaceHandle` на `alacritty_terminal` → `ProjectionEngine` → GPUI. Команды выполняются в долгоживущем shell, а не через отдельный `powershell -Command` для каждого Enter.

### Уровень A — Classic Terminal

- Рабочая локальная интерактивная shell-сессия в ConPTY.
- Поддержка PowerShell 7, Windows PowerShell 5.1 и `cmd.exe` как classic shell.
- Потоковый ввод/вывод, Unicode, CR redraw, SGR, alternate screen, resize, terminal queries/replies, Ctrl+C и корректное закрытие.
- Состояние cwd/environment/functions/aliases сохраняется внутри вкладки.
- Работает без shell integration; если integration отсутствует или запрещена политикой, терминал не блокирует ввод и не пытается автоматически повторить уже отправленную команду.

### Уровень B — ограниченный Warp-подобный composer

- Только проверенная compatibility line PowerShell **7.6 LTS + конкретная версия PSReadLine**. На дату редакции Microsoft указывает PowerShell 7.6.6 как текущий LTS; фактические версии записываются в release compatibility report.
- Однострочный composer, один submit → один block, подтверждённые command boundaries, cwd, duration и нормализованный pipeline status.
- NativePrompt включается только после валидного handshake и подтверждения обязательных capabilities.
- Private submit, enhanced multiline и точный exit code каждой внешней программы не входят в MVP.
- Если hooks, capabilities или status semantics не проходят проверку, полноценный Classic Terminal остаётся доступен.

### Поддерживаемая ОС

- **Продуктовый baseline:** Windows 11 x64 25H2 (build 26200) и более поздние общедоступные выпуски, прошедшие smoke test. На дату документа Windows 11 26H2 (build 26300) — текущий GA-выпуск; поддержка 26H2 не требует менять minimum на 26H2.
- Windows 11 26H1 не включать в поддерживаемую матрицу автоматически: Microsoft описывает её как выпуск для новых устройств, не предназначенный для in-place upgrade существующих 24H2/25H2 устройств. Добавить после проверки целевого hardware. Preflight должен проверять release identity/edition, а не только числовой build: у 26H1 build выше, но отдельная область поставки.
- Windows 11 24H2 Home/Pro не включать как актуальный продуктовый baseline после окончания обслуживания 2026-10-13. Специальная корпоративная servicing-поддержка не меняет заявленный общий минимум продукта.
- Windows 10 технически имеет ConPTY начиная с версии 1809, но Windows 10/ESU/LTSC, Windows Server и ARM64 не входят в MVP.
- Более высокий минимум выбран из соображений поддержки и lifecycle; это **не** утверждение, что ConPTY API требует Windows 11 25H2.

## 2. Основание и границы достоверности

Проверен предоставленный `nexus.zip`. SHA-256:

```text
9c3c9f04df3159ba181e3a96ba4a1be78fd7c063ec849b1d0b43c3672918c618
```

В ZIP comment присутствует `968c62b1aabc4150de4e8c5fb3f99c0b6952e0eb`; это идентификатор из архива, а не независимо подтверждённый git HEAD. Workspace: version `0.3.0`, edition `2024`, `rust-version = 1.97.1`.

Проверены manifests/lockfile, shell/session/terminal modules, Windows packaging, CI, scripts подготовки local patch и iteration-135 report. Отчёт iteration 135 сообщает о Windows build/package, но не заменяет повторяемый runtime-прогон. В рамках текущего исследования не заявляется, что были выполнены Windows GUI/ConPTY/PSReadLine/TUI tests. Сборка CI и runtime-поведение — разные доказательства.

### Факты, обнаруженные в source pack

| Место | Факт | Следствие |
|---|---|---|
| `crates/nexus-session/src/profile.rs`, `ShellProfile::resolve` | executable: config → `$SHELL` → `/bin/zsh`; cwd: config → `NEXUS_INITIAL_CWD` → process cwd → `/` | Windows default resolver неверен: нужен Windows-specific discovery |
| `crates/nexus-domain/src/shell.rs`, `ShellFamily::from_executable_name` | PowerShell распознаётся как `pwsh`/`powershell`, но имя не нормализуется по регистру и `.exe`; `cmd` отсутствует | `pwsh.exe`/`PWSH.EXE` могут попасть в `Unknown`; добавить `Cmd` |
| `crates/nexus-ui/src/pane.rs`, `shell_family()` | при отсутствии executable UI угадывает Zsh | Передавать один `ResolvedShell`, не угадывать family повторно |
| `crates/nexus-session/src/session.rs`, `spawn_resolved` | общий PTY spawn, reader/writer, resize и wait workers уже существуют | Не переписывать session engine ради Windows |
| `crates/nexus-session/src/terminal_surface.rs` | единственная live model; `Event::PtyWrite` доставляет terminal-generated replies в PTY writer | Не создавать второй parser; добавить DSR 6n regression test |
| `crates/nexus-terminal/src/projection.rs` | private OSC 633 и Classic fallback уже существуют; `version` не является достаточным gate | Проверять protocol version/caps и NativePrompt readiness на всех путях |
| `crates/nexus-session/src/session.rs`, `SessionControl::drop` | Drop сейчас может вызвать process-tree kill и child killer синхронно | Удалить блокирующий native teardown из Drop |
| `crates/nexus-process/src/lib.rs` | Windows process-tree cleanup использует Toolhelp snapshot + `TerminateProcess` | Best effort; для terminal session использовать Job Object, не параллельный double-kill |
| `crates/nexus-ssh/src/askpass.rs` | буквальная заглушка `native askpass broker is not implemented on this platform` | Это SSH authentication, а не доказательство отсутствия локального shell spawn |
| `scripts/package-windows.sh` | README внутри пакета всё ещё говорит `Windows 10 1809 or newer` | Обновить документацию и preflight до выбранного product baseline |
| `.cargo/config.toml`, `scripts/cargo-nexus.sh` | используется generated local patch `gpui-component` и target-local lockfile | CI и release обязаны использовать тот же wrapper/effective lock |
| `.github/workflows/ci.yml` | текущий workflow manual-only и вызывает Cargo напрямую | Исправить воспроизводимость, добавить push/PR Windows job |

Точное сообщение пользователя «ещё не реализовано» и путь, который его выводит, без полного текста/лога неизвестны. В коде есть несколько platform-specific заглушек, в том числе для SSH askpass и native file picker; не приписывать сообщение одной из них без диагностики.

## 3. Обязательный этап 0: установить точную причину отказа

До реализации PTY-патча добавить минимальную stage-coded диагностику и воспроизвести обычную локальную вкладку.

### Диагностический контракт

Логировать по умолчанию:

- `pane_kind` и launch stage: `ResolveShell`, `OpenPty`, `ResolveConPtyApi`, `CreatePseudoConsole`, `SpawnShell`, `CloneReader`, `TakeWriter`, `StartWorker`, `IntegrationBlocked`, `ProcessContainmentUnavailable`, `AskpassUnsupported`;
- stable error code, Win32 error/HRESULT при наличии, OS edition/build, архитектуру, версию Nexus и revision local `portable-pty` patch;
- resolved absolute executable и shell family; не писать command text, environment, terminal output, пароли или raw PTY bytes.

### Воспроизведение

1. Запустить Classic local shell с абсолютным путём к доверенному `pwsh.exe`, без enhanced integration.
2. Проверить простой ввод/вывод, `Get-Location`, `Set-Location`, `$env:NEXUS_TEST='ok'`, Unicode, Ctrl+C и закрытие.
3. Повторить с Windows PowerShell 5.1, затем `cmd.exe`.
4. Отдельно проверить SSH manager/askpass. Не путать локальный `LocalShell` со сценарием SSH authentication.
5. Сохранить полный stack/error stage, но не секретный payload. Только после этого исправлять фактический путь отказа.

**Gate:** этап 0 завершён, когда воспроизводится локальный spawn с известной стадией отказа или доказано, что ошибка находится вне local shell path. Не считать проблему исправленной только потому, что исчезла строка `not implemented`.

## 4. Архитектура и варианты

| Область | Вариант | Решение и причина |
|---|---|---|
| Запуск команды | `std::process::Command` + stdout/stderr на каждый Enter | Не использовать: теряется shell state, REPL, pipeline, TUI и парольный ввод |
| PTY | `portable-pty` → inbox ConPTY | Оставить; уже соответствует архитектуре и API проекта |
| Windows backend | Собственный Win32 ConPTY с нуля | Не выбирать, пока narrow patch к `portable-pty` достаточен |
| Shell integration | Постоянно изменять `$PROFILE` | Не выбирать: меняет поведение других терминалов и требует repair/backup |
| Shell integration | Session-local wrapper после profiles | Выбрать; при конфликте — Classic |
| Terminal model | Второй parser/renderer для UI | Не создавать; байты читаются один раз и применяются к `TerminalSurfaceHandle` |
| Concurrency | Существующие blocking workers + bounded flume | Оставить; отдельные каналы и cancellation lane достаточны для малого числа panes |
| Async runtime | Перенести terminal transport на Tokio/IOCP | Не делать без измерений; это не решает lifecycle автоматически |
| Process cleanup | Toolhelp snapshots как основной механизм | Не использовать для managed terminal sessions: races и PID reuse |
| Process cleanup | Job Object, назначенный при `CreateProcessW` | Выбрать: гарантирует принадлежность shell к job до начала исполнения |
| PowerShell hosting | Встроенный `System.Management.Automation`/runspace | Не выбирать: другая модель console/TUI и существенно большее сопровождение |
| ConPTY runtime | Собственный bundled `conpty.dll` + `OpenConsole.exe` | Deferred: дополнительная пара бинарников, versioning, packaging и compatibility matrix |

## 5. Windows resolver, shell launch и environment

### 5.1. Приоритет выбора shell

1. Явный `shell.executable` из config. Если указан путь или имя не разрешается — вернуть понятную ошибку. Не запускать другой shell без согласия пользователя. Bare executable name разрешается контролируемым PATH lookup с результатом в виде absolute path.
2. Установленный PowerShell 7 (`pwsh.exe`): сначала стандартные trusted installation paths, затем проверенные PATH directories. Не выбирать preview автоматически. Предпочесть поддерживаемую LTS line 7.6; если её нет, другой поддерживаемый stable 7.x допустим в Classic mode, но не включает enhanced composer без прохождения отдельного version gate.
3. Windows PowerShell 5.1 из системного Windows directory — classic fallback.
4. `cmd.exe` из системного Windows directory — последний default fallback и явно выбираемый classic shell.

Не использовать `$SHELL`, Git Bash `bash.exe` или `wsl.exe` как Windows default. Не выполнять shell code из кандидата ради определения версии. Проверять реальный launch/version результат и отдельно распознавать App Execution Alias, не считая alias гарантированно обычным файлом.

Для default discovery исключить текущую директорию и пустые PATH entries; не разрешать относительный путь из cwd случайно подменить стандартный shell. Явный пользовательский путь сохраняет приоритет, но его failure остаётся явной ошибкой.

### 5.2. Shell family

Windows identity нормализуется только для basename: ASCII case-insensitive, optional `.exe` suffix. Путь не переписывать string replacement и не менять его регистр. `PWSH.EXE` → PowerShell, `powershell.exe` → Windows PowerShell, `cmd.exe` → Cmd. Добавить `ShellFamily::Cmd`.

`ResolvedShell { executable, family, args, cwd, environment, integration_policy }` передаётся в `SessionIo`/UI. Убрать повторное угадывание family из UI fallback Zsh. `Unknown` в Windows не должен получать POSIX quoting/path insertion.

### 5.3. Arguments и integration bootstrap

- Classic PowerShell: `-NoLogo`; cmd: `/d` для отключения AutoRun в управляемом default launch.
- Enhanced PowerShell 7: `-NoLogo -NoExit -Command ". $env:NEXUS_PWSH_INTEGRATION_FILE"`. Аргументы передаются отдельно через `CommandBuilder`; integration path приходит environment-переменной и не интерполируется в shell code.
- PowerShell profiles сохраняются и выполняются в обычном порядке до session-local dot-source integration. `-NoProfile` — только явно выбранный recovery mode.
- Любые непустые custom `shell.args` в MVP отключают enhanced integration, особенно `-File`, `-Command`, `-EncodedCommand`, `-NonInteractive` и неизвестные комбинации. Не переписывать пользовательские аргументы.
- Integration script хранится в приложении и materialize-ится в session-local temp file с точными байтами и безопасным cleanup. Путь не строится от cwd проекта. Hook idempotent; `$PROFILE`, global PSReadLine install и machine policy не меняются.
- Не использовать `ExecutionPolicy Bypass`, `Unrestricted`, registry changes или encoded payload как обход policy. Если effective policy/Group Policy/WDAC/AppLocker блокирует script, показать понятную причину и оставить/предложить отдельный Classic/recovery запуск. Не перезапускать автоматически потенциально уже выполненную команду.

### 5.4. cwd и environment

- Cwd priority: explicit config → workspace cwd → valid `NEXUS_INITIAL_CWD` → home → valid process cwd. Для explicit invalid cwd — ошибка; автоматический источник может перейти к следующему кандидату с диагностикой.
- Native paths/environment — `PathBuf`/`OsString`, Win32 FFI — UTF-16, ConPTY stream — UTF-8. Не применять CP866/CP1251 decoder к ConPTY bytes, не выполнять глобальный `chcp 65001`.
- Environment наследуется snapshot при spawn. Windows environment keys сравниваются case-insensitive: `PATH`, `Path`, `path` — одна переменная. Overrides/removals должны давать детерминированный результат без дубликатов. Не менять environment родительского процесса.
- Не устанавливать `WT_SESSION`, выдавая Nexus за Windows Terminal. Общие `TERM`, `COLORTERM`, `TERM_PROGRAM`, `NEXUS_SESSION_ID` задаются только согласно существующему runtime contract.
- OSC 7 для local drive: корректный percent-encoded `file:///C:/...`; local UNC не превращать в remote POSIX path. Использовать `PaneKind` для различения local/remote. Если `$PWD.Provider.Name` не `FileSystem` (например Registry), не выдавать provider path за filesystem cwd: сохранять последний known filesystem cwd со stale marker либо `Unknown`; опасные filesystem actions по stale cwd требуют подтверждения.

## 6. `portable-pty` и системный ConPTY

### 6.1. Что подтверждено в exact locked release

Workspace lockfile фиксирует `portable-pty 0.9.0`, checksum:

```text
b4a596a2b3d2752d94f51fac2d4a96737b8705dddd311a32b9af47211f08671e
```

В опубликованном source `src/win/psuedocon.rs`:

- `load_conpty()` сначала открывает `kernel32.dll`, затем пробует `ConPtyFuncs::open(Path::new("conpty.dll"))` и предпочитает загруженный таким образом `conpty.dll`;
- `CreatePseudoConsole` вызывается с `PSUEDOCONSOLE_INHERIT_CURSOR | PSEUDOCONSOLE_RESIZE_QUIRK | PSEUDOCONSOLE_WIN32_INPUT_MODE`;
- `ProcThreadAttributeList::with_capacity(1)` резервирует один атрибут — `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`;
- `CreateProcessW` создаёт child в ConPTY, но не назначает ему Nexus Job Object атомарно.

В `src/win/mod.rs` exact release `0.9.0` в `WinChild::do_kill` и `WinChildKiller::kill` условие обработки `TerminateProcess` инвертировано: `res != 0` трактуется как ошибка. `WinChild::kill` поглощает ошибку через `.ok()` и возвращает `Ok(())`. Microsoft документирует противоположную семантику: успех — ненулевое значение, ошибка — ноль. `TerminateProcess` асинхронен; после успешного вызова нужен wait, если необходимо подтвердить завершение.

Текущий upstream source на `main` не следует считать доказательством поведения закреплённого crates.io release. Решение принимается по exact locked source и checksum выше.

### 6.2. Узкий local patch — обязательные изменения

Поддерживать reproducible patch к exact `portable-pty 0.9.0`, а не редактировать Cargo registry cache и не отслеживать upstream `main` автоматически.

1. **Safe inbox loader.** Получать `CreatePseudoConsole`, `ResizePseudoConsole`, `ClosePseudoConsole` из системного `kernel32.dll` через `GetModuleHandleW`/`GetProcAddress` (либо эквивалентный system-only mechanism). `Kernel32` уже является системным модулем процесса; если нужные exports отсутствуют, вернуть typed capability error. Не делать bare-name load `conpty.dll` и не искать его в cwd, app directory или PATH.
2. **`flags = 0`.** Документация Microsoft указывает `0` как стандартное создание без special functionality; публично документирован только `PSEUDOCONSOLE_INHERIT_CURSOR`. Не зависеть от внутренних `0x2`/`0x4` флагов, не являющихся частью публичного контракта. `PSEUDOCONSOLE_INHERIT_CURSOR` создаёт запрос на cursor position report и может остановить клиента, если host не отвечает. При `flags=0` всё равно тестировать DSR/DA queries и keyboard/TUI behavior.
3. **Job-aware spawn.** При создании `STARTUPINFOEXW` добавлять одновременно `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` и `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Список attribute capacity — минимум 2. Память значений, job handle и attribute list должны жить до завершения `CreateProcessW` и освобождения списка.
4. **Job policy.** Один Job Object на terminal session с `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; не разрешать breakaway. Shell должен быть назначен в job при создании, до исполнения profile и создания потомков. При отказе вложенного job/EDR/host policy вернуть `ProcessContainmentUnavailable` с native error; не запускать shell в ненадёжном режиме молча.
5. **Job ownership / FFI boundary.** Generic RAII creation/termination/close Job Object разместить в существующем audited `nexus-process` FFI boundary. `portable-pty` local patch получает минимальную зависимость на безопасный `ManagedJob` API; dependency direction допустим, поскольку `nexus-process` не зависит от `portable-pty`. Патч использует job raw handle только для `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Добавить нужный `windows-sys` feature для Job Objects в workspace dependency. Не добавлять unsafe FFI в `nexus-session`. Если в реализации обнаружится цикл зависимости, остановиться и оформить отдельное ADR, а не обходить `unsafe_code = forbid`.
6. **Kill semantics.** Исправить инверсию `TerminateProcess` в обоих местах закреплённого source, перестать проглатывать ошибки и покрыть оба return path тестами. При managed spawn `WinChildKiller::kill` должен вызывать `TerminateJobObject`, а не убивать только root process; `WinChild::do_kill`/`WinChild::kill` должны корректно обрабатывать direct-child fallback. Ни успешный `TerminateJobObject`, ни успешный `TerminateProcess` сами по себе не доказывают, что процесс уже завершён: нужен wait.
7. **RAII/rollback.** Любая ошибка после `CreatePseudoConsole` или `CreateProcessW` должна освобождать уже созданные handles/job/child. Thread creation после spawn — fallible; не оставлять `.expect(...)` на пути частично поднятой session.

**Не делать:** переносить весь ConPTY backend, добавлять собственный VT parser, класть непроверенную `conpty.dll` в ZIP или создавать универсальный DLL-loader framework. Если narrow patch начинает разрастаться, сравнить его с альтернативой на уровне отдельного ADR.

### 6.3. Почему не bundled `conpty.dll` сейчас

У `portable-pty 0.9.0` bare-name `conpty.dll` — попытка использовать sideloaded ConPTY runtime, который может быть развёрнут рядом с terminal emulator. Это может давать поведение, отличающееся от inbox ConPTY, но загрузка по неполному имени создаёт риск выбора чужой DLL из searched directories. Microsoft описывает небезопасные сценарии DLL search order.

Для выбранного Windows 11 baseline достаточно начать с inbox Kernel32 API, уменьшив размер и complexity packaging. Это продуктовый выбор, который должен быть проверен тестами TUI/resize/input. Если реальные совместимые приложения потребуют нового ConPTY implementation, отдельный supplement должен выбрать версионированную пару `conpty.dll` + `OpenConsole.exe`, абсолютный путь загрузки, provenance/signature, лицензии и compatibility matrix. Нельзя просто вернуть bare-name fallback.

### 6.4. ConPTY cursor query и upstream issue

Upstream issue [#6783](https://github.com/wezterm/wezterm/issues/6783) остаётся полезным regression reference: maintainer объясняет, что `ESC[6n` — cursor-position request, на который terminal host должен ответить; без ответа приложение может зависнуть. Это не доказывает, что `portable-pty 0.9.0` всегда неисправен: PTY-библиотека сама по себе не является terminal emulator и не обязана отвечать на VT queries.

В Nexus `TerminalSurfaceHandle` уже принимает `Event::PtyWrite` от authoritative `alacritty_terminal` и отправляет terminal-generated replies через существующий writer. Текущий тест проверяет DSR `ESC[5n` → `ESC[0n`; добавить обязательный тест `ESC[6n` → cursor-position reply, а также startup fixture, который зависает без ответа и завершается с ответом. Проверить это с реальным Windows ConPTY.

## 7. Job Object, ownership и lifecycle

### 7.1. Ownership table

| Ресурс | Единственный владелец решения | Контракт |
|---|---|---|
| Job Object | RAII `ManagedJob`, удерживаемый child/killer | `KILL_ON_JOB_CLOSE`; только lifecycle supervisor инициирует terminate для закрытия вкладки |
| Child process handle | `WinChild`/wait worker | Wait/reap и получение shell process exit; handle не закрывается до результата wait |
| `HPCON` / master | `MasterSlot` с `Option<Box<dyn MasterPty>>`, которым владеет lifecycle supervisor | Supervisor единственный, кто `take()`-ит и drops master; resize worker только заимствует слот под lock |
| Output reader | reader worker | Один reader; продолжает draining при shutdown до EOF/deadline |
| Input writer | writer worker | Один сериализатор input, terminal replies и ETX; shutdown/control не зависит от полной data queue |
| Resize requests | resize worker через `MasterSlot` | Coalescing; не вызывать native resize на UI thread; закрытие и resize сериализуются |
| Session control | `SessionControl`/shutdown sender | Drop только посылает cancellation/ставит atomic state; не блокирует и не выполняет native kill |
| Lifecycle state | lifecycle supervisor | Идемпотентная финализация; child exit и reader EOF — независимые события |

`SessionControl` не должен одновременно иметь старый синхронный `hangup_process_group(pid)`/`killer.kill()` путь и новый supervisor. Старый process-tree kill удаляется из `Drop` для managed PTY sessions; иначе остаются double-kill и гонки.

### 7.2. Startup и rollback

1. Resolver выдаёт `ResolvedShell`, валидирует cwd, собирает environment snapshot и выполняет OS preflight вне GPUI event loop.
2. Создать ConPTY и authoritative terminal model.
3. Создать Job Object и вызвать managed spawn с двумя attributes: ConPTY + Job List. Если CreateProcessW/assignment не удался — shell не должен начать исполняться.
4. Создать reader/writer и workers; каждое создание thread возвращает `Result`, без `.expect` после запуска процесса.
5. Если `try_clone_reader`, `take_writer`, reader/writer/model/projection/resize/wait/lifecycle worker creation или любая следующая операция падает, startup guard инициирует termination job, закрывает master и уже полученные handles, уведомляет запущенные workers и не возвращает usable `SessionIo`.
6. Включить `Connected`/input только после того, как обязательные transport owners активны. Integration handshake не является условием доступности Classic Terminal.

### 7.3. Shutdown state machine

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> Connected: PTY + shell + workers ready
    Starting --> Closing: startup rollback
    Connected --> Closing: close tab / force stop / app shutdown
    Connected --> Draining: shell exited
    Draining --> Closing: drain deadline / explicit close
    Closing --> Draining: job terminated + master closed
    Draining --> Closed: child exit and reader EOF
    Draining --> Closed: drain deadline; tail marked truncated
    Closing --> Failed: unrecoverable cleanup error
    Closed --> [*]
    Failed --> [*]
```

Обязательные правила:

- `Drop` только отправляет cancellation/sets atomic flag. Не ждать process, не делать Toolhelp snapshot и не закрывать `HPCON` синхронно из UI thread.
- Supervisor прекращает новые writes/resizes, посылает writer shutdown через отдельный control lane, вызывает `TerminateJobObject` для force close и инициирует close master, пока reader ещё способен дренировать output.
- Reader продолжает читать final output. После EOF или drain deadline supervisor завершает session; если deadline истёк, фиксирует `tail_truncated`/reason, а не заявляет полный drain.
- Child wait и reader EOF могут прийти в любом порядке. Хранить отдельные `child_exited`, `reader_eof`, `closing`, `tail_drained`; итоговая финализация — ровно один раз.
- `ChildExited` не должен завершать block до обработки уже доступного output. Между независимыми каналами нельзя предполагать общий порядок.
- Resize worker не должен удерживать `HPCON` после того, как supervisor забрал master из `MasterSlot`. Close/resize защищены одним коротким lock; native lock не берётся на UI thread.
- Закрытие вкладки не зависит от writer queue. ETX не может молча теряться из-за заполнения обычной очереди.
- При самостоятельном exit shell supervisor также завершает job, чтобы фоновые потомки не удерживали сессию бесконечно.
- На выбранной ОС `ClosePseudoConsole` возвращается немедленно согласно документации начиная с Windows 11 24H2, но output drain и handle release всё равно обязательны.
- Цели: вкладка закрывается без native wait на UI; normal close ≤2 с, emergency teardown ≤5 с. Это acceptance budgets, не доказательство cleanup. Rust thread нельзя безопасно убить; зависший worker остаётся диагностируемым и должен быть reaped при возможности, а не забытым.

### 7.4. Ctrl+C и завершение процессов

| Действие | Семантика |
|---|---|
| Ctrl+C при выделенном тексте | Copy согласно текущей UI policy; Ctrl+Shift+C всегда copy |
| Ctrl+C при foreground command | Отправить ETX `0x03` через общий writer; `InterruptRequested` не означает `Completed` |
| Приложение игнорирует ETX | Оставить shell как есть; force stop/close tab завершает Job Object |
| Force stop/close tab | Supervisor завершает job и закрывает ConPTY; не использовать глобальный console broadcast |
| Shell завершился сам | Записать process exit, завершить job-потомков, продолжить drain хвоста, затем финализировать |
| Nexus аварийно завершился | OS закрывает job handles; `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` завершает управляемые процессы |

`GenerateConsoleCtrlEvent` не считать эквивалентом POSIX process-group signal: CTRL_C_EVENT нельзя адресовать произвольному process group как универсальный механизм. Job Object не является security sandbox: процессы могут запускать внешние службы/tasks/WMI и другие сущности, не покрытые job. GUI-приложения, созданные внутри managed shell, могут завершиться вместе с вкладкой; это ограничение следует объяснить в документации.

Если Job assignment запрещён политикой/вложенным job, MVP возвращает `ProcessContainmentUnavailable` и не запускает shell без containment. Явный пользовательский режим «запустить без управления потомками» потребует отдельного продуктового решения и не должен включаться автоматически.

## 8. PowerShell integration и native composer

### 8.1. Compatibility policy

- Enhanced mode поддерживает только PowerShell 7.6 LTS с закреплённой/проверенной PSReadLine. На релизе записывать exact `pwsh --version`, PSReadLine module version и Windows build.
- Windows PowerShell 5.1 и `cmd.exe` — только Classic Terminal в MVP.
- Не требовать от конечного пользователя Python, Git Bash, SDK или Cactus runtime.
- Session-local `.ps1` не изменяет `$PROFILE`, machine execution policy или глобальные PSReadLine bindings.
- Custom prompt/profile может быть несовместим; при конфликте — Classic без потери возможности выполнять команды.

### 8.2. Protocol v2

Сохранять существующий private OSC 633 + standard OSC 133 wire format. Private marker разрешает следующий OSC 133 event только в пределах текущих parser rules:

```text
ESC ] 633;Nexus;session=<session-id>;version=2;shell=powershell;event=A;caps=osc133,osc7,pipeline-status,single-line-submit ST
ESC ] 133;A ST
```

Аналогичные пары для B/C/D. D передаёт нормализованный pipeline status `0`/`1`; OSC 7 передаёт cwd. Capabilities объявляются только после успешной проверки соответствующего механизма. `line-clear`, `private-history`, `native-exit-code` и `multiline` в MVP не объявлять.

Parser обязан проверять:

- `version=2`; отсутствующая или неизвестная версия не становится `NexusVerified`;
- корректные обязательные поля `session`, `shell`, `event`, `caps`; неполный или неизвестный capability set оставляет Classic mode;
- совпадение session ID и допустимую последовательность marker; malformed/foreign/replayed markers не должны запускать команды или filesystem actions;
- ограничение payload length и существующую clipboard/OSC policy.

Session ID защищает от случайного смешения сессий, но не является криптографической границей: дочерний процесс наследует environment и может подделать output. Через markers нельзя разрешать самовыполнение команд, filesystem mutations или передачу секретов.

### 8.3. Hooks и lifecycle

1. После обычных profiles проверить interactive shell и PSReadLine. Сохранить исходные `prompt`, `PSConsoleHostReadLine` и bindings. Повторная загрузка не устанавливает второй набор hooks.
2. Wrapper `PSConsoleHostReadLine` вызывает исходный reader ровно один раз. Принятую непустую команду отмечает C перед возвратом shell host. Не заменять выполнение на `Invoke-Expression` и не создавать второй child.
3. Wrapper `prompt` в самом начале сохраняет `$?`, `$LASTEXITCODE` и статус предыдущего submit до logging/helper operations. После завершившейся команды публикует D, затем A, cwd, исходный prompt и B. На первом prompt D отсутствует. Exceptions в пользовательском prompt приводят к integration degraded, но shell не должен исчезать.
4. Empty Enter, Ctrl+C в line editor и незавершённая конструкция не создают ложный completed block. Nested shell/native password input остаются passthrough; prompt text/тишина/regexp не считаются доказательством завершения.
5. Если hooks/PSReadLine отсутствуют, profile conflict, policy restriction, desync или capability loss — не запускать команду повторно; отключить composer и оставить terminal живым.

### 8.4. NativePrompt — один жёсткий capability gate

`NativePrompt` включается только если одновременно выполнены все условия:

- private protocol marker имеет `version=2`, совпадает session ID и shell family;
- required `osc133`, `osc7`, `pipeline-status`, `single-line-submit` capabilities подтверждены и события A/B/C/D соответствуют state machine;
- prompt находится в clean state, нет pending native submit и нет desync;
- integration startup завершилась в разрешённый timeout;
- UI input routing находится в exclusive composer mode;
- отдельный spike доказал отсутствие частичного PSReadLine input после обычной команды, Ctrl+C, TUI exit и окна D→B. Если это доказательство зависит от line-clear, capability включается только после проверки конкретного transport/key binding.

**UI-only disable недостаточно.** Один и тот же `supports_native_composer()`/capability contract проверяется в parser/projection, UI, фактическом submit API и startup automation. `prompt_start()` на A не должен сам по себе переводить сессию в NativePrompt; требуются clean prompt, B и capabilities.

### 8.5. Input routing без недоказанного line-clear

Не регистрировать arbitrary CSI `ESC[99;78~` как гарантированный PSReadLine key binding: официальный `Set-PSReadLineKeyHandler` документирует keys/key chords, а не произвольные CSI byte strings.

В MVP использовать эксклюзивную маршрутизацию:

- в NativePrompt keyboard input принадлежит GPUI composer; обычные пользовательские клавиши не отправляются в PSReadLine;
- при submit отправляется одна однострочная команда с CR через существующий serialized writer;
- после downgrade composer submit блокируется, никакая команда не replay-ится; session остаётся Classic до закрытия/создания новой вкладки;
- если integration не готова за startup timeout, сессия переходит в Classic и **не делает late upgrade** в рамках этой сессии. Это сознательно более консервативно, чем v1: оно удаляет недоказанный line-clear протокол и уменьшает риск исполнения частичного shell input.
- Если future UX требует late upgrade, отдельный spike должен доказать clear/reset без потери текста на реальной PSReadLine и конфликтов key bindings. До этого не добавлять capability.

### 8.6. Quoting, multiline, status и privacy

**Typed text:** передавать shell-текст после существующей CRLF normalization, NUL/size validation и добавления завершающего CR. Не shell-escape всю команду и не дробить её на argv в Rust. Для PowerShell отключить POSIX-specific trailing-backslash warnings либо добавить консервативный PowerShell scanner.

**Generated paths/actions:** добавить `PowerShellQuoter` для существующего `ShellQuoter`: single quotes с удвоением `'`; double-quoted context требует PowerShell backtick escaping, не `\\`. Запуск quoted executable требует call operator `&`; quoting одного аргумента не равен безопасному построению полной команды. Для `cmd.exe` generated actions/completion insertion в MVP выключены. Drag/drop path не должен вставлять raw fallback при отсутствии quoter.

**Multiline:** enhanced composer принимает только одну строку. Multi-line draft сохраняется и предлагает перейти в Classic с явным paste confirmation; нельзя отправлять LF как несколько независимых команд или частично исполнять native block. Enhanced multiline — отдельная compatibility feature, включается только после теста «один submit, одна команда, один block, нет раннего исполнения».

**Status:** D хранит pipeline status как `0`/`1`, с provenance `PowerShellPipeline`. Это не native exit code. `$LASTEXITCODE` может быть старым после cmdlet; `cmd /c exit 7` может дать pipeline failure `1`, а `exit 7` завершает сам shell с process exit code `7`. Точный exit code каждой внешней команды отложен. До реализации проверить `$?` на non-terminating errors, `throw`, native failure, user prompt, nested prompt и profile hooks.

**Private mode:** не предлагать Windows private submit и не переводить его автоматически в обычный submit. `queue_submit_private_with_source` возвращает `Unsupported` до любой записи в PTY, пока нет проверенной PSReadLine history suppression, которая сохраняет пользовательский `AddToHistoryHandler` и устраняет гонки. Не записывать passwords/raw terminal bytes в history/logs.

## 9. Data model, concurrency и performance

### 9.1. Минимальные изменения модели

| Тип/поле | Назначение |
|---|---|
| `ResolvedShell { executable, family, args, cwd, environment, integration_policy }` | Один результат resolution для session и UI |
| `ShellFamily::Cmd` + Windows name normalization | Верная family для `cmd.exe`, `.exe` и case-insensitive identity |
| `ManagedJob` в `nexus-process` | RAII Job Object, kill-on-close, explicit terminate; безопасный handle API для PTY patch |
| `WindowsSessionPolicy` / Windows PTY factory | Inbox ConPTY, flags=0, managed spawn; не менять Unix factory |
| `LifecycleState` + shutdown control lane | Starting/Connected/Closing/Draining/Closed/Failed |
| `CompletionStatusSource` | Отличать `PowerShellPipeline`, Unix shell status и `ProcessExit` |
| `supports_native_composer()` | Единый protocol/capability gate для UI, submit и startup automation |
| stage-coded diagnostics | Отличать resolver/PTY/spawn/worker/integration/askpass/containment failures |

`InteractionMode` остаётся режимом ввода/представления, а не состоянием OS process lifecycle. Не использовать `Exited`/`Disconnected` как синоним отсутствующей shell integration.

Не заводить новый DB/storage слой. SQLite history остаётся; новые поля сериализации должны иметь backward-compatible defaults. Перед миграцией проверить реальный путь сериализации/SQL schema; добавление поля в Rust struct не означает автоматического изменения схемы. Rollback/чтение старой истории — release test.

### 9.2. Worker pipeline

```mermaid
flowchart TD
    PTY[ConPTY output] --> Reader[Reader worker]
    Reader --> Model[TerminalSurfaceHandle]
    Model --> Projection[ProjectionEngine observer]
    Model --> UI[GPUI snapshots/revisions]
    UI --> Writer[Serialized input writer]
    Writer --> PTYIN[ConPTY input]
    Life[Lifecycle supervisor] --> PTY
    Life --> Writer
    Life --> Job[Managed Job Object]
```

Стрелки lifecycle обозначают ownership/cleanup, а не то, что supervisor производит terminal output. Terminal bytes читаются один раз, модель обновляется один раз; UI читает snapshots/revisions. Legacy `io.rs::ChannelReader` не превращать во второй live model.

- Сохранить blocking reader/writer workers, bounded flume, latest-wins wakeup capacity 1 и resize coalescing.
- `submit()`/ack wait, wait/resize/kill не вызываются на GPUI loop. Queue full возвращает понятный `WouldBlock`, без spin.
- Один writer сериализует user bytes, terminal replies и ETX. Использовать `write_all` с обработкой partial writes.
- Shutdown/force-close имеет отдельный control lane/atomic cancellation, не зависящий от обычной input queue.
- Reader/model/projection sends при shutdown cancellation-aware. Не дропать произвольные live output chunks для скорости; можно coalesce presentation wakeups.
- `ChildExited`/final state не должны теряться из-за `try_send` на полной очереди; supervisor хранит terminal state, UI получает итоговый snapshot.
- Не останавливать output draining для inactive/hidden tab: иначе foreground process может заблокироваться на заполненном pipe.
- Resize dimensions для ConPTY clamp в `1..=32767` (Win32 `COORD` signed 16-bit), pixel sizes = 0. Grid model/backend должны совпадать.

### 9.3. Очереди и acceptance budgets

В source pack output queues имеют capacity 128 chunks до 256 KiB на hop (теоретически около 32 MiB на hop). Raw/semantic copies могут временно увеличить память; это расчёт по constants, а не измеренный RSS. Не менять все capacity заранее.

Добавить byte accounting и trace metrics; aggregate queued input limit — 4 MiB/session поверх count limit/max command size. На закреплённой Windows 11 x64 release machine проверить:

- input-to-paint p95 ≤50 мс под соседним output stream;
- empty Classic shell ready p95 ≤2 с на warm filesystem; enhanced prompt ≤3 с при clean profile;
- 100 MiB fixture output дренируется, footer не теряется, UI остаётся отзывчивым;
- 100 create/close cycles без линейного роста owned handles/threads;
- 8 idle panes не вызывают постоянной перерисовки; inactive tabs продолжают draining;
- замеры памяти/очередей и machine/version/seed записываются в report.

Это целевые acceptance criteria, не результаты исследования.

## 10. Build, CI, packaging и release

### 10.1. Reproducible patch/lock

Сохранить project toolchain Rust `1.97.1`; не обновлять весь workspace до latest ради этой задачи. Текущий `scripts/cargo-nexus.sh` materialize-ит только `gpui-component 0.5.1`; его нужно расширить подготовкой exact `portable-pty 0.9.0` patch. Не редактировать Cargo registry cache. Generated sources живут под `target/nexus-third-party/` и каждый раз проверяются по fingerprints исходника и patch.

- Добавить `scripts/prepare-portable-pty-windows-patch.sh` (имя допустимо адаптировать), который берёт exact locked release, проверяет checksum, создаёт local source copy и применяет проверяемый diff.
- Generated Cargo config должен patch-ить оба пакета и задавать один effective lockfile.
- Prepare step должен fail-fast, если source checksum, patch revision, license file или expected symbols не совпадают.
- После изменения lockfile явно обновить effective lock в prepare workflow; остальные команды выполнять с `--locked`.
- `cargo metadata --locked` и `cargo tree -d` проверяют, что нет двух несовместимых `portable-pty` или terminal core и что patch действительно используется.
- Provenance релиза включает base Cargo.lock SHA, effective lock SHA, patch revisions/checksums, Rust toolchain, MSVC/SDK и fxc version.

### 10.2. CI

- Существующие macOS checks сохранить по смыслу; сначала привести их к единому wrapper/effective lock.
- Добавить `pull_request` и `push` jobs; Windows runner — закреплённый доступный label (например, `windows-2025`, если он остаётся доступен на момент реализации), а не плавающий label без проверки.
- Все cargo `fmt/check/test/clippy/build` jobs используют один prepared dependency graph. Отсутствующий generated patch — hard failure, не silent fallback на crates.io source.
- Windows headless job: resolver/unit tests, ConPTY integration tests, lifecycle/Job Object tests, release compile и package structure check.
- Release build обязателен: `cargo check` не доказывает GPUI shader/package runtime. Сохранить `nexus_export_shader_compiler()`/`GPUI_FXC_PATH` preflight.
- GitHub-hosted Server runner не доказывает GUI/IME/GPU/TUI correctness. Отдельная интерактивная Windows 11 desktop acceptance обязательна до preview.
- Actions pin-ить полными commit SHA при реализации, permissions минимизировать, release credentials доступны только protected release job. Не сохранять terminal output с секретами в CI artifacts.

Пример целевого pipeline в Git Bash после расширения wrapper:

```bash
./scripts/cargo-nexus.sh fmt --all -- --check
./scripts/cargo-nexus.sh check --locked --workspace --all-targets
./scripts/cargo-nexus.sh test --locked --workspace
./scripts/cargo-nexus.sh clippy --locked --workspace --all-targets -- -D warnings
./scripts/cargo-nexus.sh build --locked --release -p nexus-app
./scripts/package-windows.sh
```

Это требуемая схема, а не утверждение, что текущие scripts уже готовят второй patch.

### 10.3. Portable ZIP и update

- Обновить `scripts/package-windows.sh` README: Windows 11 25H2+ x64 baseline, PowerShell 7 не обязателен для Classic Terminal, PowerShell 7.6 LTS/PSReadLine нужен только для enhanced mode, ограничения private/multiline и Classic fallback.
- ZIP содержит `nexus-terminal.exe`, Resources по фактическим lookup paths, integration assets, third-party licenses/NOTICE, version/architecture/minimum OS и checksum. Не включать `conpty.dll`/`OpenConsole.exe` в MVP.
- Smoke test из распакованного `dist` пути с пробелами и кириллицей, запущенного из Explorer и не из repository cwd. Проверить без Git/Python/Rust/PowerShell 7/Cactus; отсутствие optional Cactus не блокирует terminal.
- Internal preview может быть unsigned с явной пометкой. Публичный release — Authenticode signing, timestamp, `signtool verify`, checksum и release provenance. Подпись не гарантирует отсутствие SmartScreen reputation warning.
- Update — вручную: закрыть app/sessions, распаковать новую portable version в новый каталог, сохранить config/history в app data, проверить rollback. Не overwrite работающий EXE. Не подключать production auto-update до отдельного signed manifest/channel/rollback supplement.

### 10.4. Dependencies, license и security

| Компонент | Базовая версия/политика | Действие |
|---|---|---|
| `portable-pty` | `0.9.0` + Nexus patch | Exact checksum, reproducible diff, regression tests и upstream tracking; не следить за `main` автоматически |
| GPUI | `0.2.2` | Оставить; Windows release smoke обязателен |
| `alacritty_terminal` | `0.25.1` | Оставить single model/parser |
| `gpui-terminal` | `0.1.0` | Не создавать второй session/model |
| `gpui-component` | `0.5.1` + existing semantic patch | Проверить LICENSE/NOTICE именно materialized source перед публичным release |
| Windows APIs | Inbox ConPTY + Job Objects | Не redistributable DLL bundle для MVP |
| PowerShell | 7.6 LTS enhanced; 5.1 classic | Проверять exact versions в release matrix; PowerShell обновляет пользователь/администратор |

Перед каждым release выполнить audit effective lock по актуальной RustSec DB и license/source policy; сохранить timestamp/DB revision и результаты triage. SBOM/NOTICE строить по фактическому resolved graph и local patches. Исследование не запускало dependency audit, поэтому нельзя заявлять отсутствие уязвимостей.

## 11. Тестовая матрица и критерии приёмки

Добавить небольшой Rust fixture executable: echo Unicode, raw input, stream-with-footer, child/grandchild tree, exit code, terminal query. Основные ConPTY tests не должны зависеть от Python на конечной машине.

| ID | Проверка | Критерий |
|---|---|---|
| W01 | Resolver: config, trusted `pwsh`, PATH, Windows PowerShell 5.1, cmd | Absolute path/family детерминированы; `.exe`/case; cwd shadow и stale `$SHELL` покрыты |
| W02 | Нет `pwsh`, integration отсутствует/disabled | 5.1/cmd реально выполняют команды в Classic |
| W03 | `Set-Location`, `$env:NEXUS_TEST`, alias/function/pipeline | State сохраняется внутри вкладки и изолирован между вкладками |
| W04 | Unicode, кириллица, `C:\Тест папка\a'b` | Нет mojibake; typed text не искажается; generated quoting не допускает injection |
| W05 | `Get-ChildItem`, non-terminating error, `throw`, native failure, `exit 7` | Pipeline status и process exit различаются; stale `$LASTEXITCODE` не используется как новый status |
| W06 | Обычный/custom profile, prompt, oh-my-posh/foreign OSC, hook reload | Нет двойных hooks/ложных boundaries; conflict → Classic |
| W07 | Execution policy block, нет PSReadLine, unsupported args | Shell usable или точная ошибка; policy не меняется; нет повторного выполнения |
| W08 | Composer single-line submit, previous partial input, TUI exit и race D→B | Один submit/один block; C/D в правильном порядке; clean PSReadLine buffer доказан; иначе B остаётся выключенным |
| W09 | Multi-line draft/cancel/paste | Enhanced не исполняет частично; draft сохранён; Classic требует явного paste confirmation |
| W10 | Ctrl+C на `Start-Sleep`, foreground fixture, незавершённой строке, native input | Interrupt не считается Completed; shell остаётся usable, пока не force-stop |
| W11 | Native TUI, alternate screen, arrows/F-keys, resize | Навигация и возврат в prompt работают; UI не перехватывает TUI keys |
| W12 | DSR `ESC[5n`, cursor query `ESC[6n`, DA, SGR, CR redraw, split UTF-8/OSC | Terminal replies проходят через authoritative writer; нет startup deadlock |
| W13 | Rapid resize, минимальный/максимальный grid | `COORD` не overflow; model/backend dimensions согласованы |
| W14 | Shell exit с footer, EOF before/after wait, crash | Хвост показан либо отмечен truncated; ровно один final event |
| W15 | Close под high output, idle, blocked input, child/grandchild dev server | UI responsive; managed descendants исчезают; нет retained handles/workers |
| W16 | Force terminate Nexus, 100 open/close cycles, nested-job runner | Job cleanup и resource plateau подтверждены; assignment errors не скрываются |
| W17 | Malformed/foreign/replayed OSC, malicious child output | Markers не выполняют действия; limits соблюдены; desync не включает composer |
| W18 | Local drive, UNC, spaces/percent/кириллица, Registry provider, remote POSIX | Cwd не классифицируется неправильно; stale cwd не используется для опасных actions |
| W19 | Private Windows submission API/UI | Отклонено до PTY write; нет silent non-private execution |
| W20 | DLL sideload test | Безопасный loader не загружает специально помещённый `conpty.dll` из cwd/PATH |
| W21 | Kill result contract | `TerminateProcess` success/failure mapping корректен; после success wait подтверждает exit |
| W22 | Partial-startup rollback | Ошибка каждого этапа после spawn завершает job и освобождает созданные ресурсы |
| W23 | Packaged ZIP из Explorer без dev tools и PowerShell 7 | Classic работает; Resources найдены вне repo cwd; PowerShell 7 не обязателен |
| W24 | macOS zsh/bash regression | Existing bootstrap/native blocks/private history/TUI/cleanup сохраняются |
| W25 | 8 tabs, 100 MiB output, p95 input/startup/close | Reproducible performance report соответствует §9.3 |

Для A обязательны W01–W04, Classic-часть W07, W10–W18, W20–W25 и platform unit tests. Для B добавляются W05–W09 и W19. Пропущенный GUI/TUI/real-machine test помечается `not run`; compile/clippy green не означает, что тест пройден.

## 12. План работ и оценка

Оценка — rough order of magnitude после статического анализа, не commitment.

| Этап | Результат | Оценка | Gate |
|---|---|---:|---|
| 0. Baseline reproduction | Точный error path, OS/shell versions, stage diagnostics | 1–2 чел.-дня | Известно, local spawn это или SSH askpass/другая подсистема |
| 1. Managed Classic Terminal | Resolver, safe ConPTY loader/flags, Job Object, lifecycle supervisor, rollback | 7–12 чел.-дней | A matrix и отсутствие orphan/hang |
| 2. PowerShell integration spike | Реальный PowerShell/PSReadLine prototype: hooks, C/D, status, profile conflicts | 2–4 чел.-дня | Решение go/no-go для B; A не блокируется |
| 3. Enhanced composer | Session wrapper, protocol v2/caps, single-line blocks/status/cwd, quoting | 5–9 чел.-дней | B matrix проходит на закреплённой compatibility line |
| 4. Hardening/release | CI/effective lock, packaging, license notices, performance, desktop QA | 5–8 чел.-дней | W20–W25 + macOS regression |

Полный A+B: ориентировочно **20–35 человеко-дней**, примерно 4–7 календарных недель для двух разработчиков с review/QA и резервом. Уровень A — самостоятельный полезный milestone; если PSReadLine spike не проходит, выпускается A, а B остаётся выключенным и оформляется отдельным milestone.

Распределение: разработчик 1 — session/backend/Windows lifecycle/Job Object; разработчик 2 — resolver/shell bootstrap/protocol/UI/CI. FFI, shutdown ownership и patch diff требуют взаимного review.

## 13. Риски, решения и оставшиеся вопросы

| Риск/неизвестность | Решение в v2 | Остаточная работа |
|---|---|---|
| Точный текст «не реализовано» неизвестен | Этап 0 и stage-coded diagnostics | Нужен фактический runtime log/stack trace |
| Inbox ConPTY отличается от bundled OpenConsole ConPTY | MVP выбирает inbox Kernel32 и `flags=0` ради простоты и безопасной загрузки | Реальный Win11 test: TUI/input/resize/DSR; при провале отдельное сравнение с bundled pair |
| `portable-pty 0.9.0` upstream issue #6783 | Не трактовать issue как доказательство, что любой PTY spawn сломан; ответить на terminal queries, проверить `CSI 6n` | Runtime regression test на Windows |
| Job assignment запрещён EDR/nested-job policy | Не делать тихий downgrade; возвращать `ProcessContainmentUnavailable` | Проверить CI/корпоративные desktop; отдельное ADR для возможного user-approved uncontained mode |
| PSReadLine status/prompt hooks различаются по версиям/profile | B gated by prototype, required caps and version pin | Прототип и compatibility report |
| Arbitrary CSI line-clear не гарантирован | Не использовать; exclusive composer input routing, no late upgrade | Отдельный spike только если нужен late upgrade |
| Закрытие session может оставить блокированный worker | Supervisor, Job Object, reader drain, deadlines, observable worker state | Runtime tests на high output, app crash и 100 cycles |
| Windows PowerShell/cmd не поддерживают rich blocks | Classic-only; не обещать enhanced | При необходимости отдельный supplement |
| Private history не доказана | Private API отклоняет Windows submit до PTY write | PSReadLine `AddToHistoryHandler` design/prototype |
| CI использует другой dependency graph | Подготовка обоих patches + effective lock в едином wrapper | Проверить чистый checkout на macOS и Windows |
| License/NOTICE `gpui-component 0.5.1` | Не заявлять непроверенную лицензию | Exact materialized source audit до public release |
| Windows GUI/IME/GPU/TUI не проверены source pack report-ом | Desktop QA отдельно от CI | Обязательная ручная acceptance перед preview |

## 14. Что должно быть в implementation handbook

Этот supplement фиксирует архитектуру и product decisions. Перед кодированием следует оформить короткий implementation handbook с:

1. Exact patch manifest для `portable-pty 0.9.0`: base checksum, diff, patch revision, license, rebase/remove procedure и tests.
2. Конкретными signatures для `ManagedJob` в `nexus-process` и изменения `PROC_THREAD_ATTRIBUTE_JOB_LIST` в local `portable-pty` source; RAII/inheritance rules.
3. Ownership diagram `HPCON`/master slot/reader/writer/child wait/job/supervisor и rollback для каждой ошибки после spawn.
4. Полной state machine shutdown, cancellation lane, EOF/wait/drain deadlines и правилами idempotent finalization.
5. Windows resolver test vectors, custom args policy, cwd drive/UNC/provider cases и shell-family normalization.
6. Exact OSC 633/133 v2 protocol, required capabilities, status provenance, malformed/replayed marker handling и single gate на всех submit paths.
7. PowerShell wrapper fragments только после runtime prototype: сохранение исходных prompt/read-line hooks, status capture, idempotent reload, profile conflicts, policy failure.
8. CI recipe для обоих local patches, effective lock fingerprints, `cargo metadata/tree`, `--locked`, packaging и release provenance.
9. Диагностический контракт: OS build, app/patch revision, resolved shell path, stage/error code, lifecycle state, EOF/wait/drain state и worker/queue/handle counts — без raw commands/output/env по умолчанию.
10. Windows desktop QA checklist с pass/fail/not-run, versions, timings и известными ограничениями.

## 15. Первичные источники

Все изменчивые факты ниже проверялись 16.10.2026. В первую очередь использованы exact locked release source и официальная документация Microsoft/PowerShell. Upstream `main` используется только для сравнения, не как контракт `portable-pty 0.9.0`.

### Windows / ConPTY / process lifecycle

- Microsoft, [Windows 11 release information](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information) — GA releases, build numbers и servicing dates, включая 25H2/26H2 и специальный scope 26H1.
- Microsoft, [Supported versions of Windows client](https://learn.microsoft.com/en-us/windows/release-health/supported-versions-windows-client) — текущая таблица support dates по edition.
- Microsoft, [CreatePseudoConsole](https://learn.microsoft.com/en-us/windows/console/createpseudoconsole) — ConPTY API, flags и requirements.
- Microsoft, [Creating a pseudoconsole session](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session) — synchronous pipes, separate communication workers, `STARTUPINFOEX`, close/drain.
- Microsoft, [ClosePseudoConsole](https://learn.microsoft.com/en-us/windows/console/closepseudoconsole) — финальный output/drain и немедленный return начиная с Windows 11 24H2.
- Microsoft, [DLL search order](https://learn.microsoft.com/en-us/windows/win32/dlls/dynamic-link-library-search-order) — риски загрузки DLL по searched name.
- Microsoft, [UpdateProcThreadAttribute](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute) — `PROC_THREAD_ATTRIBUTE_JOB_LIST`, lifetime атрибутных данных.
- Microsoft, [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) — kill-on-close и process management.
- Microsoft, [TerminateProcess](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess) — BOOL return semantics и asynchronous termination.
- Microsoft, [GenerateConsoleCtrlEvent](https://learn.microsoft.com/en-us/windows/console/generateconsolectrlevent) — ограничения console/process-group delivery.

### Exact PTY dependency

- `portable-pty 0.9.0`, [published Windows child/killer source](https://docs.rs/crate/portable-pty/0.9.0/source/src/win/mod.rs) — exact release; подтверждает инвертированную проверку `TerminateProcess`.
- `portable-pty 0.9.0`, [published ConPTY source](https://docs.rs/crate/portable-pty/0.9.0/source/src/win/psuedocon.rs) — exact release; подтверждает bare-name `conpty.dll`, flags и single ConPTY attribute.
- `portable-pty 0.9.0`, [published Cargo manifest](https://docs.rs/crate/portable-pty/0.9.0/source/Cargo.toml) и [MIT license](https://docs.rs/crate/portable-pty/0.9.0/source/LICENSE.md) — закреплённая версия и license.
- Upstream, [issue #6783: portable-pty 0.9.0 doesn't work on Windows](https://github.com/wezterm/wezterm/issues/6783) — DSR `ESC[6n` и необходимость ответа terminal host; issue остаётся regression reference, а не универсальным доказательством дефекта PTY.

### PowerShell

- Microsoft, [PowerShell Support Lifecycle](https://learn.microsoft.com/en-us/powershell/scripting/install/powershell-support-lifecycle?view=powershell-7.6) — stable/LTS lines и support dates.
- Microsoft, [Set-PSReadLineKeyHandler](https://learn.microsoft.com/en-us/powershell/module/psreadline/set-psreadlinekeyhandler?view=powershell-7.6) — documented key/chord bindings.
- Microsoft, [about_Pwsh](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_pwsh?view=powershell-7.6) — launch flags/command semantics.
- Microsoft, [PowerShell profiles](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_profiles?view=powershell-7.6) — profile order/context.
- Microsoft, [Execution policies](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_execution_policies?view=powershell-7.6) — policy precedence/Group Policy.
- Microsoft, [Set-PSReadLineOption](https://learn.microsoft.com/en-us/powershell/module/psreadline/set-psreadlineoption?view=powershell-7.6) — `AddToHistoryHandler`; not sufficient by itself to claim a race-free private submit implementation.
- Reference implementation, [VS Code PowerShell shell integration](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/terminal/common/scripts/shellIntegration.ps1) — example of prompt/read-line wrapping, not a ready-made Nexus integration.

### Build / release / security

- Cargo, [resolver.lockfile-path configuration](https://doc.rust-lang.org/cargo/reference/config.html#resolverlockfile-path) — current workspace effective-lockfile design.
- GitHub, [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) — runner labels/OS availability; recheck the exact label during implementation.
- GitHub, [Actions security hardening](https://docs.github.com/en/actions/security-for-github-actions/security-guides/security-hardening-for-github-actions) — pinning actions and limiting permissions.
- Microsoft, [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) — Authenticode signing/verification.
- RustSec, [Advisory Database](https://rustsec.org/) — source for release-time dependency audit; audit results are not claimed by this research.

## Итоговое архитектурное обязательство

На Windows отсутствие rich shell integration ухудшает composer/block UX, но не должно лишать пользователя возможности выполнять команды в настоящем локальном Classic Terminal. Любой platform/spawn/containment failure диагностируется отдельно; unsupported enhanced features отключаются без повторного исполнения команды. Уровень A выпускается независимо от успеха уровня B.
