#!/usr/bin/env python3
"""Build deterministic multilingual router/eval corpora for Nexus intent routing.

This is release/developer tooling only. The shipped application does not execute Python and does
not contain language-specific runtime rules. Languages are added here as training/evaluation data.
"""

from __future__ import annotations

import json
import random
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TRAIN = ROOT / "assets/intent/training/router-training.jsonl"
EVAL_DIR = ROOT / "assets/intent/eval"
EXTERNAL = ROOT / ".intent-data/generated/external-actions.jsonl"

# Semantic families are intentionally coarser than concrete command recipes. The tiny router only
# establishes a neighborhood; Needle remains responsible for the final typed action selection.
SEEDS: dict[str, dict[str, list[str]]] = {
    "network.inspect": {
        "en": [
            "who is using port {port}",
            "what process owns port {port}",
            "what is listening on {port}",
            "show listeners",
            "list listening tcp ports",
            "show network interfaces",
            "show routing table",
            "which process has {port}",
        ],
        "ru": [
            "кто занимает порт {port}",
            "какой процесс слушает порт {port}",
            "что слушает {port}",
            "покажи слушающие порты",
            "список открытых портов",
            "покажи сетевые интерфейсы",
            "покажи таблицу маршрутов",
        ],
        "multi": [
            "qué proceso usa el puerto {port}",
            "wer benutzt port {port}",
            "quel processus utilise le port {port}",
            "qual processo usa a porta {port}",
            "który proces używa portu {port}",
            "який процес займає порт {port}",
        ],
    },
    "network.control": {
        "en": [
            "close port {port}",
            "free port {port}",
            "stop the listener on {port}",
            "kill the process using port {port}",
            "terminate listener on {port}",
        ],
        "ru": [
            "закрой порт {port}",
            "освободи порт {port}",
            "останови слушатель на {port}",
            "убей процесс который занимает порт {port}",
            "останови процесс на порту {port}",
        ],
        "multi": [
            "cierra el puerto {port}",
            "beende den prozess auf port {port}",
            "ferme le port {port}",
            "feche a porta {port}",
            "закрий порт {port}",
        ],
    },
    "network.connectivity": {
        "en": [
            "ping {host}",
            "check connectivity to {host}",
            "resolve dns for {host}",
            "lookup dns {host}",
            "test network reachability of {host}",
        ],
        "ru": [
            "пропингуй {host}",
            "проверь доступность {host}",
            "проверь dns {host}",
            "разреши dns для {host}",
            "проверь сеть до {host}",
        ],
        "multi": [
            "haz ping a {host}",
            "ping {host} bitte",
            "teste la connexion vers {host}",
            "verifique o ping de {host}",
            "перевір доступність {host}",
        ],
    },
    "web.request": {
        "en": [
            "show http headers for {url}",
            "fetch headers from {url}",
            "download {url} to {file}",
            "save {url} as {file}",
        ],
        "ru": [
            "покажи http заголовки {url}",
            "получи заголовки {url}",
            "скачай {url} в {file}",
            "сохрани {url} как {file}",
        ],
        "multi": [
            "descarga {url} en {file}",
            "lade {url} nach {file}",
            "télécharge {url} vers {file}",
            "baixe {url} para {file}",
        ],
    },
    "remote.ssh": {
        "en": [
            "ssh to {host}",
            "connect to {host} over ssh",
            "open ssh session to {host}",
            "connect as admin to {host} with ssh",
            "ssh to {host} on port 2222",
        ],
        "ru": [
            "подключись по ssh к {host}",
            "зайди по ssh на {host}",
            "открой ssh соединение с {host}",
            "подключись к серверу {host} по ssh",
        ],
        "multi": [
            "conéctate por ssh a {host}",
            "verbinde per ssh mit {host}",
            "connecte-toi en ssh à {host}",
            "conecte via ssh em {host}",
            "підключись по ssh до {host}",
        ],
    },
    "process.inspect": {
        "en": [
            "show top cpu processes",
            "show top memory processes",
            "inspect pid {pid}",
            "find process named nginx",
            "show process tree",
            "what is pid {pid}",
        ],
        "ru": [
            "покажи процессы которые грузят cpu",
            "покажи процессы по памяти",
            "покажи процесс pid {pid}",
            "найди процесс nginx",
            "покажи дерево процессов",
        ],
        "multi": [
            "muestra los procesos con más cpu",
            "zeige prozess {pid}",
            "montre les processus les plus gourmands",
            "mostre o processo {pid}",
        ],
    },
    "process.control": {
        "en": [
            "stop pid {pid}",
            "kill process {pid}",
            "terminate pid {pid}",
            "stop process nginx",
            "terminate process named nginx",
        ],
        "ru": [
            "останови pid {pid}",
            "убей процесс {pid}",
            "заверши pid {pid}",
            "останови процесс nginx",
            "заверши процесс nginx",
        ],
        "multi": [
            "detén el proceso {pid}",
            "beende pid {pid}",
            "arrête le processus {pid}",
            "pare o processo {pid}",
            "зупини процес {pid}",
        ],
    },
    "files.find": {
        "en": [
            "find rust files",
            "find files named {file}",
            "find large files",
            "locate {file} under this directory",
            "show files larger than 1 gb",
        ],
        "ru": [
            "найди rust файлы",
            "найди файл {file}",
            "найди большие файлы",
            "покажи файлы больше гигабайта",
            "найди {file} в этой папке",
        ],
        "multi": [
            "busca el archivo {file}",
            "finde datei {file}",
            "trouve le fichier {file}",
            "encontre o arquivo {file}",
        ],
    },
    "text.search": {
        "en": [
            "search for TODO in source",
            "find text error in files",
            "grep for timeout",
            "search rust files for unsafe",
            "find the string connection refused",
        ],
        "ru": [
            "найди TODO в исходниках",
            "найди текст error в файлах",
            "поищи timeout",
            "найди строку connection refused",
            "ищи unsafe в rust файлах",
        ],
        "multi": [
            "busca TODO en los archivos",
            "suche nach timeout im code",
            "cherche TODO dans les fichiers",
            "procure TODO nos arquivos",
        ],
    },
    "filesystem.inspect": {
        "en": [
            "show directory sizes",
            "show free disk space",
            "which folders are largest",
            "tail {file}",
            "show last lines of {file}",
        ],
        "ru": [
            "покажи размеры папок",
            "покажи свободное место на диске",
            "какие папки самые большие",
            "покажи хвост {file}",
            "последние строки {file}",
        ],
        "multi": [
            "muestra espacio libre en disco",
            "zeige ordnergrößen",
            "montre l'espace disque",
            "mostre o espaço livre em disco",
        ],
    },
    "archive": {
        "en": [
            "zip folder logs",
            "create zip archive from logs",
            "extract archive.zip",
            "unzip archive.zip",
        ],
        "ru": [
            "заархивируй папку logs",
            "создай zip из logs",
            "распакуй archive.zip",
            "извлеки archive.zip",
        ],
        "multi": [
            "comprime la carpeta logs",
            "entpacke archive.zip",
            "extrais archive.zip",
            "extraia archive.zip",
        ],
    },
    "media": {
        "en": [
            "convert demo.mov to mp4",
            "extract audio from demo.mp4",
            "make mp3 from video",
        ],
        "ru": [
            "сконвертируй demo.mov в mp4",
            "извлеки аудио из demo.mp4",
            "сделай mp3 из видео",
        ],
        "multi": [
            "convierte demo.mov a mp4",
            "wandle demo.mov in mp4 um",
            "convertis demo.mov en mp4",
        ],
    },
    "image": {
        "en": [
            "convert image.webp to png",
            "resize logo.png to 512x512",
            "scale image to 1024x1024",
        ],
        "ru": [
            "сконвертируй image.webp в png",
            "уменьши logo.png до 512x512",
            "измени размер картинки",
        ],
        "multi": [
            "redimensiona logo.png a 512x512",
            "skaliere logo.png auf 512x512",
            "redimensionne logo.png",
        ],
    },
    "git": {
        "en": [
            "show git status",
            "show git diff",
            "show recent git commits",
            "show current git branch",
        ],
        "ru": [
            "покажи git status",
            "покажи git diff",
            "последние git коммиты",
            "покажи текущую git ветку",
        ],
        "multi": [
            "muestra git status",
            "zeige git diff",
            "montre les derniers commits git",
            "mostre git status",
        ],
    },
    "docker": {
        "en": [
            "list running docker containers",
            "show docker logs for api",
            "inspect docker container api",
            "restart docker container api",
            "stop docker container api",
        ],
        "ru": [
            "покажи docker контейнеры",
            "покажи логи docker контейнера api",
            "покажи docker inspect api",
            "перезапусти docker контейнер api",
            "останови docker контейнер api",
        ],
        "multi": [
            "muestra contenedores docker",
            "zeige docker logs für api",
            "affiche les conteneurs docker",
            "reinicie o container docker api",
        ],
    },
    "service": {
        "en": [
            "show service nginx status",
            "restart service nginx",
            "stop service nginx",
            "start service nginx",
        ],
        "ru": [
            "покажи статус сервиса nginx",
            "перезапусти сервис nginx",
            "останови сервис nginx",
            "запусти сервис nginx",
        ],
        "multi": [
            "reinicia el servicio nginx",
            "starte dienst nginx neu",
            "redémarre le service nginx",
            "reinicie o serviço nginx",
        ],
    },
    "logs": {
        "en": [
            "show logs for nginx",
            "tail service logs",
            "show system logs",
            "show recent service errors",
        ],
        "ru": [
            "покажи логи nginx",
            "покажи логи сервиса",
            "покажи системные логи",
            "последние ошибки сервиса",
        ],
        "multi": [
            "muestra los logs de nginx",
            "zeige system logs",
            "montre les logs nginx",
            "mostre logs do nginx",
        ],
    },
    "python": {
        "en": ["create python venv .venv", "make virtual environment .venv"],
        "ru": ["создай python venv .venv", "создай виртуальное окружение .venv"],
        "multi": [
            "crea un entorno virtual python .venv",
            "erstelle python venv .venv",
            "crée un venv python .venv",
        ],
    },
    "data": {
        "en": ["pretty print input.json", "format json file input.json"],
        "ru": ["красиво покажи input.json", "отформатируй json input.json"],
        "multi": ["formatea input.json", "formatiere input.json", "formate input.json"],
    },
    "other": {
        "en": [
            "why is docker slow",
            "what is systemd",
            "help with networking",
            "fix my server",
            "explain kubernetes",
            "what should I do",
            "why does this fail",
            "hello there",
        ],
        "ru": [
            "почему docker тормозит",
            "что такое systemd",
            "помоги с сетью",
            "почини мой сервер",
            "объясни kubernetes",
            "что мне делать",
            "почему это не работает",
            "привет",
        ],
        "multi": [
            "por qué docker es lento",
            "was ist systemd",
            "explique kubernetes",
            "por que isso falha",
            "що таке systemd",
        ],
    },
}

VALUES = {
    "port": ["3000", "5432", "8000", "8080", "8443", "9000"],
    "pid": ["123", "1234", "4242", "6553"],
    "host": ["8.8.8.8", "1.2.3.4", "example.com", "db01.internal", "server-2"],
    "url": ["https://example.com", "https://example.com/file.zip"],
    "file": ["app.log", "config.toml", "input.json", "archive.zip"],
}


# Extra training-only paraphrases target known semantic confusions without weakening the held-out
# template split. These are release data, not runtime keyword rules.
TRAIN_ONLY_SEEDS: dict[str, dict[str, list[str]]] = {
    "other": {
        "en": [
            "why is docker slow",
            "why does docker use so much memory",
            "explain docker performance",
            "why is this service failing",
        ],
        "ru": [
            "почему docker тормозит",
            "почему docker ест много памяти",
            "объясни производительность docker",
            "почему сервис падает",
        ],
        "multi": [
            "por qué docker es lento",
            "warum ist docker langsam",
            "pourquoi docker est lent",
        ],
    },
    "process.inspect": {
        "en": [
            "which process is pid {pid}",
            "show information for pid {pid}",
            "tell me about process id {pid}",
            "identify pid {pid}",
        ],
        "ru": [
            "что за процесс с pid {pid}",
            "информация о процессе pid {pid}",
        ],
        "multi": [
            "qué proceso es pid {pid}",
            "welcher prozess hat pid {pid}",
            "quel processus correspond au pid {pid}",
        ],
    },
    "process.control": {
        "en": [
            "stop process id {pid}",
            "terminate process with pid {pid}",
            "end pid {pid}",
        ],
        "ru": [
            "останови процесс с pid {pid}",
            "заверши процесс pid {pid}",
            "убей pid {pid}",
        ],
        "multi": [
            "detén pid {pid}",
            "beende den prozess mit pid {pid}",
            "arrête le pid {pid}",
        ],
    },
    "filesystem.inspect": {
        "en": [
            "show the biggest folders",
            "which directories take the most space",
            "largest directories here",
        ],
        "ru": [
            "покажи самые большие папки",
            "какие каталоги занимают больше всего места",
            "самые крупные директории",
        ],
        "multi": [
            "zeige die größten ordner",
            "qué carpetas son las más grandes",
            "montre les plus gros dossiers",
            "mostre as maiores pastas",
        ],
    },
}


def expand(template: str) -> list[str]:
    items = [template]
    for key, choices in VALUES.items():
        marker = "{" + key + "}"
        if marker in template:
            items = [text.replace(marker, value) for text in items for value in choices]
    return items


def augment(text: str) -> set[str]:
    variants = {text, text + "?", text + "."}
    if len(text) > 3:
        variants.add(text[0].upper() + text[1:])
    return variants


def records() -> list[dict[str, str]]:
    result: list[dict[str, str]] = []
    for family, languages in SEEDS.items():
        for language, templates in languages.items():
            for template in templates:
                for text in expand(template):
                    for variant in augment(text):
                        result.append(
                            {"text": variant, "family": family, "language": language}
                        )
    # Stable dedupe.
    unique = {(row["text"], row["family"]): row for row in result}
    return sorted(
        unique.values(), key=lambda row: (row["family"], row["language"], row["text"])
    )


def write_jsonl(path: Path, rows: list[dict[str, str]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows),
        encoding="utf-8",
    )


def main() -> None:
    # Split by whole seed templates before augmentation. This prevents punctuation/capitalization
    # variants of the same sentence from leaking into both train and eval and makes the reported
    # router metrics a more honest paraphrase-generalization signal.
    rng = random.Random(76)
    train: list[dict[str, str]] = []
    eval_rows: list[dict[str, str]] = []
    for family, languages in sorted(SEEDS.items()):
        for language, templates in sorted(languages.items()):
            templates = list(templates)
            rng.shuffle(templates)
            eval_count = max(1, len(templates) // 5)
            eval_templates = templates[:eval_count]
            train_templates = templates[eval_count:]
            for template in train_templates:
                for text in expand(template):
                    for variant in augment(text):
                        train.append(
                            {"text": variant, "family": family, "language": language}
                        )
            for template in eval_templates:
                for text in expand(template):
                    eval_rows.append(
                        {"text": text, "family": family, "language": language}
                    )

    for family, languages in sorted(TRAIN_ONLY_SEEDS.items()):
        for language, templates in sorted(languages.items()):
            for template in templates:
                for text in expand(template):
                    for variant in augment(text):
                        train.append(
                            {"text": variant, "family": family, "language": language}
                        )

    if EXTERNAL.exists():
        external_rows = [
            json.loads(line)
            for line in EXTERNAL.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        valid_families = set(SEEDS)
        for item in external_rows:
            family = item.get("family")
            if family in valid_families and item.get("text"):
                language = item.get("language", "multi")
                language = language if language in {"en", "ru", "multi"} else "multi"
                train.append(
                    {
                        "text": item["text"],
                        "family": family,
                        "language": language,
                        "weight": 0.10,
                    }
                )
        print(f"family-router external weak rows considered: {len(external_rows)}")

    # Stable dedupe within each split; the template split ensures there is no exact cross-split
    # source phrase before parameter expansion.
    weighted_train: dict[tuple[str, str], dict] = {}
    for row in train:
        key = (row["text"], row["family"])
        if key not in weighted_train or float(row.get("weight", 1.0)) > float(
            weighted_train[key].get("weight", 1.0)
        ):
            weighted_train[key] = row
    train = list(weighted_train.values())
    eval_rows = list({(row["text"], row["family"]): row for row in eval_rows}.values())
    train.sort(key=lambda row: (row["family"], row["language"], row["text"]))
    eval_rows.sort(key=lambda row: (row["family"], row["language"], row["text"]))

    write_jsonl(TRAIN, train)
    for language in ("en", "ru", "multi"):
        write_jsonl(
            EVAL_DIR / f"router-{language}.jsonl",
            [row for row in eval_rows if row["language"] == language],
        )
    write_jsonl(EVAL_DIR / "router-all.jsonl", eval_rows)
    print(f"router training rows: {len(train)}")
    print(f"router eval rows: {len(eval_rows)}")


if __name__ == "__main__":
    main()
