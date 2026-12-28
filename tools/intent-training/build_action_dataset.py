#!/usr/bin/env python3
"""Build the offline action-level routing corpus for Nexus command tips.

Unlike runtime rules, these utterances are training/evaluation data. The shipped Rust runtime sees
only a compact learned linear classifier. New human languages therefore expand data, not routing
branches. The family router remains the high-recall semantic layer; this action router specializes
within confusable DevOps families before Needle.
"""

from __future__ import annotations

import json
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "assets/intent/command-recipes.toml"
REGRESSIONS = ROOT / "assets/intent/eval/command-tip-regressions.jsonl"
TRAIN = ROOT / "assets/intent/training/action-router-training.jsonl"
EVAL = ROOT / "assets/intent/eval/action-router-reviewed.jsonl"
EXTERNAL = ROOT / ".intent-data/generated/external-actions.jsonl"

# These are intentionally concentrated on high-confusion operational actions. They are examples
# for a learned classifier, not keyword lists consumed by the application.
EXTRA: dict[str, list[str]] = {
    "net.find_port": [
        "which app owns port 8080",
        "find the listener on 8080",
        "process bound to 5432",
        "кто держит порт 8080",
        "что заняло 3000 порт",
        "процесс на порту 5432",
        "qué proceso escucha el puerto 8080",
        "welcher prozess lauscht auf port 8080",
    ],
    "net.close_port": [
        "free up port 8080",
        "terminate the listener on 3000",
        "kill whatever owns port 5432",
        "освободи 8080 порт",
        "заверши то что слушает 3000",
        "убери процесс с порта 5432",
    ],
    "net.ping": [
        "ping 8.8.8.8",
        "test whether 1.1.1.1 is reachable",
        "check host reachability example.com",
        "пропингуй адрес 8.8.8.8",
        "проверь доступность 1.1.1.1",
        "есть ли связь с example.com",
        "haz ping a 8.8.8.8",
        "teste la connexion vers 1.1.1.1",
    ],
    "net.dns": [
        "resolve example.com",
        "dns lookup example.com",
        "show dns records for example.com",
        "разреши dns example.com",
        "покажи dns записи example.com",
        "узнай ip через dns example.com",
        "résous le dns de example.com",
        "dns auflösung example.com",
    ],
    "net.trace_route": [
        "traceroute to 8.8.8.8",
        "trace route to example.com",
        "show hops to 1.1.1.1",
        "trace network path to example.com",
        "трассировка до 8.8.8.8",
        "трассируй маршрут до example.com",
        "покажи хопы до 1.1.1.1",
        "покажи путь пакетов до example.com",
        "traza la ruta a 8.8.8.8",
        "route zu 8.8.8.8 verfolgen",
    ],
    "net.routes": [
        "show local routing table",
        "list local routes",
        "display route table",
        "покажи таблицу маршрутизации",
        "покажи локальные маршруты",
        "таблица маршрутов системы",
    ],
    "remote.ssh_connect": [
        "ssh 8.8.8.8",
        "connect to 8.8.8.8 using ssh",
        "open an ssh session to server.example.com",
        "подключись по ssh к 8.8.8.8",
        "ssh на server.example.com",
        "зайди на сервер 1.2.3.4 по ssh",
        "conéctate por ssh a 1.2.3.4",
        "verbinde per ssh mit 1.2.3.4",
    ],
    "docker.ps": [
        "docker processes",
        "show docker processes",
        "running docker containers",
        "list docker containers",
        "процессы docker",
        "покажи доккер контейнеры",
        "список запущенных docker контейнеров",
        "покажи процессы доккера",
        "что запущено в доккере",
        "список контейнеров доккера",
        "процессы доккера",
        "процессы в доккере",
        "покажи процессы в доккере",
        "какие процессы доккера",
        "список процессов доккера",
        "доккер список процессов",
        "покажи запущенное в доккере",
        "какие контейнеры запущены в доккере",
        "какие docker контейнеры сейчас работают",
        "выведи запущенные контейнеры docker",
        "что запущено в docker",
        "contenedores docker en ejecución",
    ],
    "docker.logs": [
        "docker logs api",
        "show logs from docker container api",
        "tail container api logs",
        "логи docker api",
        "покажи логи доккер контейнера api",
        "логи контейнера api",
    ],
    "docker.inspect": [
        "docker inspect api",
        "inspect container api",
        "show docker metadata for api",
        "информация о docker контейнере api",
        "покажи docker inspect api",
        "инспект контейнера api",
    ],
    "docker.stop": [
        "stop docker container api",
        "docker stop api",
        "terminate container api",
        "останови docker контейнер api",
        "останови доккер api",
        "docker stop api",
    ],
    "docker.restart": [
        "restart docker container api",
        "docker restart api",
        "bounce container api",
        "перезапусти docker контейнер api",
        "рестарт доккер api",
        "docker restart api",
    ],
    "proc.top": [
        "top cpu processes",
        "show processes by cpu",
        "which processes use most cpu",
        "процессы по cpu",
        "какие процессы грузят процессор",
        "покажи процессы cpu",
    ],
    "proc.top_memory": [
        "top memory processes",
        "show processes by ram",
        "which processes use most memory",
        "процессы по памяти",
        "кто ест оперативную память",
        "покажи процессы по ram",
    ],
    "proc.inspect_pid": [
        "inspect pid 1234",
        "what is process 4242",
        "show details for pid 900",
        "что за pid 1234",
        "покажи процесс 4242",
        "информация pid 900",
    ],
    "proc.stop": [
        "kill pid 1234",
        "stop process 4242",
        "terminate pid 900",
        "убей pid 1234",
        "останови процесс 4242",
        "заверши pid 900",
    ],
    "service.status": [
        "service nginx status",
        "is nginx running",
        "check nginx service",
        "статус сервиса nginx",
        "работает ли сервис nginx",
        "проверь nginx сервис",
    ],
    "service.logs": [
        "service nginx logs",
        "show logs for nginx service",
        "tail nginx service logs",
        "логи сервиса nginx",
        "покажи логи nginx сервиса",
        "последние логи сервиса nginx",
    ],
    "service.start": [
        "start service nginx",
        "start nginx service",
        "start the nginx daemon",
        "включи сервис nginx",
        "запусти службу nginx",
        "подними nginx сервис",
        "стартани сервис nginx",
    ],
    "service.stop": [
        "stop service nginx",
        "stop nginx service",
        "stop the nginx daemon",
        "выключи сервис nginx",
        "остановить службу nginx",
        "заверши службу nginx",
    ],
    "service.restart": [
        "restart service nginx",
        "restart nginx service",
        "restart the nginx daemon",
        "рестарт сервиса nginx",
        "перезапустить службу nginx",
        "перезапусти службу nginx",
        "перезапуск сервиса nginx",
    ],
    "logs.system": [
        "show system logs",
        "recent operating system logs",
        "system log messages",
        "покажи системные логи",
        "последние логи системы",
        "системный журнал",
    ],
    "git.status": [
        "git status please",
        "working tree status",
        "статус git",
        "состояние git репозитория",
    ],
    "git.diff": [
        "git diff please",
        "show working tree diff",
        "покажи изменения git",
        "разница git",
    ],
    "git.log": ["git history", "recent commits", "история git", "последние коммиты"],
    "git.branch": [
        "current git branch",
        "what branch am i on",
        "текущая ветка git",
        "какая git ветка",
    ],
    "fs.free_space": [
        "disk free space",
        "show disk free",
        "свободное место на диске",
        "сколько места на диске",
    ],
    "fs.disk_usage": [
        "directory sizes",
        "largest folders",
        "размеры папок",
        "какие папки занимают место",
    ],
    "fs.tail": [
        "tail app.log",
        "last lines of app.log",
        "хвост app.log",
        "последние строки app.log",
    ],
    "fs.find_files": [
        "find rust files",
        "locate config.toml",
        "найди rust файлы",
        "найди config.toml",
    ],
    "fs.search_text": [
        "search TODO in files",
        "grep timeout in source",
        "найди TODO в файлах",
        "поищи timeout в коде",
    ],
    "media.video_mp4": [
        "convert sample.mov to mp4",
        "transcode clip.mkv to mp4",
        "make an mp4 from video.mov",
        "перекодируй clip.mkv в mp4",
        "сделай mp4 из video.mov",
        "переконвертируй sample.mov как mp4",
        "перекодировать source.mkv в mp4",
        "convierte sample.mov a mp4",
    ],
    "media.extract_audio": [
        "extract audio from demo.mp4",
        "make mp3 from clip.mov",
        "извлеки аудио из demo.mp4",
        "сделай mp3 из clip.mov",
    ],
    "media.probe": [
        "inspect sample.mp4 metadata",
        "show codec info for clip.mov",
        "ffprobe sample.mp4",
        "какой кодек у clip.mov",
        "информация ffprobe sample.mp4",
        "инфо о видео sample.mp4",
        "характеристики video.mp4",
        "кодек и метаданные movie.mov",
        "параметры медиа clip.mp4",
    ],
    "image.convert": [
        "convert image.webp to png",
        "convert photo.png to jpg",
        "сконвертируй image.webp в png",
        "преобразуй photo.png в jpg",
    ],
    "image.resize": [
        "resize logo.png to 512x512",
        "scale photo.jpg to 1024x768",
        "уменьши logo.png до 512x512",
        "измени размер photo.jpg до 1024x768",
    ],
    "image.identify": [
        "inspect logo.png metadata",
        "show image dimensions for photo.jpg",
        "magick identify logo.png",
        "покажи параметры logo.png",
        "узнай размер photo.jpg",
        "метаданные картинки logo.png",
    ],
    "document.convert": [
        "convert report.md to html",
        "convert notes.md to docx",
        "make markdown from report.html",
        "сконвертируй report.md в html",
        "преобразуй notes.md в docx",
        "сделай markdown из report.html",
        "convierte report.md a html",
        "wandle notes.md in docx um",
    ],
}

NEGATIVES = [
    "why is docker slow",
    "what is systemd",
    "help with networking",
    "explain ssh",
    "what is traceroute",
    "почему docker тормозит",
    "что такое systemd",
    "помоги с сетью",
    "объясни ssh",
    "что такое трассировка",
    "подключись по ssh",
    "трассировка до",
    "ping",
    "останови процесс",
    "docker",
]


def rows_from_regressions() -> list[dict[str, str]]:
    rows: list[dict[str, str]] = []
    for line in REGRESSIONS.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        item = json.loads(line)
        # Missing-target/no-tip cases belong to TipGate + entity compatibility evaluation. The
        # ActionRouter answers the narrower semantic question "which operation is this about?";
        # treating an incomplete SSH request as semantic `other` conflates two pipeline layers.
        if item.get("expected_action") is None:
            continue
        rows.append({"text": item["query"], "action": item["expected_action"]})
    return rows


def simple_variants(text: str) -> set[str]:
    text = " ".join(text.strip().split())
    variants = {text, text.lower()}
    # Character n-grams already give typo/morphology robustness; augmentation only changes neutral
    # punctuation/whitespace and deliberately avoids runtime-like keyword transformations.
    variants.add(text.rstrip("?!.,"))
    variants.add(text.rstrip("?!.,") + "?")
    return {value for value in variants if value}


def main() -> None:
    catalog = tomllib.loads(CATALOG.read_text(encoding="utf-8"))
    recipe_ids = {recipe["id"] for recipe in catalog["recipe"]}

    # The reviewed regression corpus is a true phrase-level holdout. Do not train on exact
    # normalized evaluation utterances: otherwise the apparent action-router precision is mostly
    # memorization and cannot justify automatic command tips. Similar paraphrases are allowed,
    # because morphology/wording generalization is exactly what this tiny router must learn.
    reviewed = rows_from_regressions()
    critical = [
        {"text": "подключись по ssh к 8.8.8.8", "action": "remote.ssh_connect"},
        {"text": "трассировка до 8.8.8.8", "action": "net.trace_route"},
        {"text": "доккер процессы", "action": "docker.ps"},
        {"text": "docker процессы", "action": "docker.ps"},
        {"text": "why is docker slow", "action": "other"},
        {"text": "explain ssh keys", "action": "other"},
        {"text": "что такое traceroute", "action": "other"},
    ]
    eval_rows = reviewed + critical
    eval_texts = {" ".join(row["text"].strip().lower().split()) for row in eval_rows}

    rows: list[dict[str, str]] = []
    for action, examples in EXTRA.items():
        if action not in recipe_ids:
            raise SystemExit(f"action seed references missing recipe: {action}")
        rows.extend({"text": text, "action": action} for text in examples)
    rows.extend({"text": text, "action": "other"} for text in NEGATIVES)
    if EXTERNAL.exists():
        external_rows = [
            json.loads(line)
            for line in EXTERNAL.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        for item in external_rows:
            if item.get("action") in recipe_ids:
                rows.append(
                    {"text": item["text"], "action": item["action"], "weight": 0.10}
                )
        print(f"action-router external weak rows considered: {len(external_rows)}")

    # Ensure every current action has canonical semantic training signal without adding runtime
    # language rules. Exact holdout strings are filtered after neutral augmentation below.
    for recipe in catalog["recipe"]:
        rows.append({"text": recipe["title"], "action": recipe["id"]})
        rows.append(
            {
                "text": recipe["semantic_tool_name"].replace("_", " "),
                "action": recipe["id"],
            }
        )

    expanded: list[dict[str, str]] = []
    for row in rows:
        # Public corpora are already naturally diverse. Do not multiply weak rows with punctuation
        # variants: that previously turned ~3k weak examples into ~9k training rows and drowned the
        # curated DevOps decision surface. Curated examples keep neutral augmentation.
        row_weight = float(row.get("weight", 1.0))
        variants = simple_variants(row["text"]) if row_weight >= 1.0 else {row["text"]}
        for variant in variants:
            normalized = " ".join(variant.strip().lower().split())
            if normalized in eval_texts:
                continue
            expanded_row: dict = {"text": variant, "action": row["action"]}
            if "weight" in row:
                expanded_row["weight"] = row["weight"]
            expanded.append(expanded_row)
    unique: dict[tuple[str, str], dict] = {}
    for row in expanded:
        key = (row["text"], row["action"])
        if key not in unique or float(row.get("weight", 1.0)) > float(
            unique[key].get("weight", 1.0)
        ):
            unique[key] = row
    train = sorted(unique.values(), key=lambda row: (row["action"], row["text"]))
    TRAIN.parent.mkdir(parents=True, exist_ok=True)
    TRAIN.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in train) + "\n",
        encoding="utf-8",
    )

    EVAL.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in eval_rows) + "\n",
        encoding="utf-8",
    )
    print(f"action-router training rows: {len(train)}")
    print(f"action-router reviewed holdout rows: {len(eval_rows)}")


if __name__ == "__main__":
    main()
