#!/usr/bin/env python3
"""Build the three-way pre-Cactus display-intent corpus.

The gate answers a product question, not a shell question:
  auto_tip      - safe to consider for an automatic command tip;
  explicit_only - actionable/technical but incomplete or ambiguous, only probe on explicit hotkey;
  no_tip        - explanation/chatter/real shell text should not trigger the helper.

Action labels are intentionally not used by the gate. This keeps the decision independent from the
later semantic router and gives us a dedicated precision surface for automatic UX.
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ACTION_TRAIN = ROOT / "assets/intent/training/action-router-training.jsonl"
TRAIN = ROOT / "assets/intent/training/tip-gate-training.jsonl"
EVAL = ROOT / "assets/intent/eval/tip-gate-reviewed.jsonl"

EXPLICIT_ONLY = [
    # English incomplete/ambiguous operational requests.
    "connect over ssh",
    "ssh to",
    "connect to server",
    "trace route to",
    "traceroute to",
    "show logs",
    "restart service",
    "stop process",
    "kill process",
    "find file",
    "search files",
    "resize image",
    "convert image",
    "convert video",
    "convert document",
    "docker logs",
    "docker inspect",
    "service status",
    "show port owner",
    "check port",
    "download file",
    "show container logs",
    "connect to remote host",
    "check dns",
    "look up hostname",
    # Russian.
    "подключись по ssh",
    "подключись к серверу",
    "трассировка до",
    "покажи логи",
    "перезапусти сервис",
    "останови процесс",
    "убей процесс",
    "найди файл",
    "найди в файлах",
    "измени размер картинки",
    "сконвертируй картинку",
    "перекодируй видео",
    "сконвертируй документ",
    "логи доккера",
    "инспект контейнера",
    "статус сервиса",
    "кто занимает порт",
    "проверь порт",
    "скачай файл",
    "подключись к удаленному хосту",
    "проверь dns",
    "узнай адрес хоста",
    # Additional multilingual examples. They improve gate language generalization without adding
    # any runtime language dictionaries.
    "conecta por ssh",
    "traza la ruta a",
    "muestra los logs",
    "reinicia el servicio",
    "convierte la imagen",
    "verbinde per ssh",
    "route verfolgen zu",
    "zeige die logs",
    "dienst neu starten",
    "bild konvertieren",
    "connecte-toi en ssh",
    "affiche les logs",
    "redémarre le service",
    "convertis l'image",
    "show logs for that service",
    "show logs for this service",
    "restart this service",
    "restart the current service",
    "trace route there please",
    "trace network path there",
    "convert the current video",
    "resize this image",
    "inspect that container",
    "покажи логи того сервиса",
    "покажи логи текущего сервиса",
    "перезапусти этот демон",
    "перезапусти текущую службу",
    "покажи сетевой маршрут туда",
    "трассируй маршрут туда",
    "преобразуй текущее видео",
    "измени размер этой картинки",
    "проверь тот контейнер",
    "zeige logs für diesen dienst",
    "starte diesen dienst neu",
]

NO_TIP = [
    # Explanations/questions/general chatter.
    "why is docker slow",
    "what is docker",
    "what is systemd",
    "explain ssh",
    "how does ssh work",
    "help with networking",
    "why is my server slow",
    "what is traceroute",
    "explain ffmpeg",
    "how does pandoc work",
    "what is imagemagick",
    "tell me about kubernetes",
    "hello terminal",
    "thanks",
    "what should i learn about linux",
    "why does port 8080 matter",
    "is docker good",
    "how to become devops engineer",
    "compare docker and podman",
    "explain git branches",
    "почему docker тормозит",
    "что такое docker",
    "что такое systemd",
    "объясни ssh",
    "как работает ssh",
    "помоги с сетью",
    "почему сервер тормозит",
    "что такое трассировка",
    "объясни ffmpeg",
    "как работает pandoc",
    "что такое imagemagick",
    "расскажи про kubernetes",
    "привет терминал",
    "спасибо",
    "что учить для linux",
    "зачем нужен порт 8080",
    "docker хороший",
    "как стать devops",
    "сравни docker и podman",
    "объясни ветки git",
    "qué es docker",
    "explica ssh",
    "por qué mi servidor es lento",
    "was ist docker",
    "erkläre ssh",
    "warum ist mein server langsam",
    "qu'est-ce que docker",
    "explique ssh",
    "why would docker help",
    "why should i use ssh",
    "what happens when a service restarts",
    "is traceroute safe",
    "when should i use ffmpeg",
    "can pandoc convert everything",
    "зачем использовать docker",
    "почему стоит использовать ssh",
    "что происходит при рестарте сервиса",
    "безопасна ли трассировка",
    "когда использовать ffmpeg",
    "умеет ли pandoc конвертировать всё",
    # Real shell snippets are intentionally negative for the natural-language helper. The normal
    # terminal/completion pipeline owns them.
    "docker ps",
    "git status",
    "cargo check",
    "cargo test",
    "ffmpeg -i in.mov out.mp4",
    "magick input.png output.jpg",
    "pandoc README.md -o README.html",
    "ssh user@example.com",
    "ping 8.8.8.8",
    "traceroute 8.8.8.8",
    "ps aux",
    "lsof -i :8080",
    "du -sh .",
]

REVIEWED_EVAL = [
    # AUTO_TIP: deliberately different surface forms from hand-written action seeds.
    ("which local program has tcp port 8080 open", "auto_tip"),
    ("show me the running containers in docker", "auto_tip"),
    ("connect through ssh to 1.1.1.1", "auto_tip"),
    ("trace the network path to example.com", "auto_tip"),
    ("tell me which process is consuming the most ram", "auto_tip"),
    ("convert clip.mov into an mp4 file", "auto_tip"),
    ("scale avatar.png to 256x256", "auto_tip"),
    ("turn notes.md into html", "auto_tip"),
    ("какая локальная программа слушает порт 8080", "auto_tip"),
    ("покажи какие контейнеры сейчас запущены через docker", "auto_tip"),
    ("соединись по ssh с 1.1.1.1", "auto_tip"),
    ("покажи сетевой маршрут до example.com", "auto_tip"),
    ("какой процесс больше всех расходует память", "auto_tip"),
    ("сделай из clip.mov файл mp4", "auto_tip"),
    ("сделай avatar.png размером 256x256", "auto_tip"),
    ("преобразуй notes.md в html документ", "auto_tip"),
    ("muestra los contenedores docker en ejecución", "auto_tip"),
    ("conéctate por ssh a 1.1.1.1", "auto_tip"),
    ("zeige laufende docker-container", "auto_tip"),
    ("verbinde dich per ssh mit 1.1.1.1", "auto_tip"),
    # EXPLICIT_ONLY.
    ("connect to the machine over ssh", "explicit_only"),
    ("trace the route there", "explicit_only"),
    ("show the service logs", "explicit_only"),
    ("restart that service", "explicit_only"),
    ("convert this video", "explicit_only"),
    ("подключись к машине по ssh", "explicit_only"),
    ("покажи маршрут до него", "explicit_only"),
    ("покажи логи этого сервиса", "explicit_only"),
    ("перезапусти этот сервис", "explicit_only"),
    ("перекодируй это видео", "explicit_only"),
    ("conecta por ssh al servidor", "explicit_only"),
    ("zeige die service-logs", "explicit_only"),
    # NO_TIP.
    ("why would i use docker here", "no_tip"),
    ("explain why ssh uses keys", "no_tip"),
    ("is ffmpeg better than another encoder", "no_tip"),
    ("how do linux services work", "no_tip"),
    ("почему здесь вообще нужен docker", "no_tip"),
    ("расскажи зачем ssh ключи", "no_tip"),
    ("что лучше ffmpeg или другой кодировщик", "no_tip"),
    ("как устроены сервисы linux", "no_tip"),
    ("docker ps", "no_tip"),
    ("git status", "no_tip"),
    ("ssh root@1.1.1.1", "no_tip"),
    ("ffmpeg -i source.mov out.mp4", "no_tip"),
    ("por qué usar docker", "no_tip"),
    ("warum ssh-schlüssel verwenden", "no_tip"),
]


def normalize(text: str) -> str:
    return " ".join(text.strip().lower().split())


def simple_variants(text: str) -> set[str]:
    text = " ".join(text.strip().split())
    return {text, text.lower(), text.rstrip("?!.,"), text.rstrip("?!.,") + "?"}


def main() -> None:
    eval_rows = [{"text": text, "class": label} for text, label in REVIEWED_EVAL]
    eval_texts = {normalize(row["text"]) for row in eval_rows}

    rows: list[dict[str, str]] = []
    for line in ACTION_TRAIN.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        item = json.loads(line)
        # External CLI corpora answer "what command is this description about?", not the product
        # question "should Nexus interrupt typing with an automatic tip?". Keep weak rows out of
        # TipGate so public positive-only command descriptions cannot collapse NO_TIP/EXPLICIT_ONLY.
        if float(item.get("weight", 1.0)) < 0.75:
            continue
        label = "no_tip" if item["action"] == "other" else "auto_tip"
        rows.append({"text": item["text"], "class": label})
    rows.extend({"text": text, "class": "explicit_only"} for text in EXPLICIT_ONLY)
    rows.extend({"text": text, "class": "no_tip"} for text in NO_TIP)

    # Weight the negative/explicit decision surface by duplication. The runtime cost is unchanged,
    # while the classifier sees enough abstention examples not to collapse into the abundant
    # actionable class inherited from the action-router corpus.
    rows.extend({"text": text, "class": "explicit_only"} for text in EXPLICIT_ONLY)
    rows.extend({"text": text, "class": "no_tip"} for text in NO_TIP)
    rows.extend({"text": text, "class": "no_tip"} for text in NO_TIP)

    expanded: list[dict[str, str]] = []
    for row in rows:
        for variant in simple_variants(row["text"]):
            if not variant or normalize(variant) in eval_texts:
                continue
            # Preserve deliberate repeated hard negatives / explicit-only examples as sample
            # weights. Exact text duplication is a simple, dependency-free weighting mechanism
            # for the stdlib SGD trainer.
            expanded.append({"text": variant, "class": row["class"]})

    train = sorted(expanded, key=lambda row: (row["class"], row["text"]))
    TRAIN.parent.mkdir(parents=True, exist_ok=True)
    TRAIN.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in train) + "\n",
        encoding="utf-8",
    )
    EVAL.parent.mkdir(parents=True, exist_ok=True)
    EVAL.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in eval_rows) + "\n",
        encoding="utf-8",
    )
    counts = {
        label: sum(row["class"] == label for row in train)
        for label in ("auto_tip", "explicit_only", "no_tip")
    }
    print(f"tip-gate training rows: {len(train)} {counts}")
    print(f"tip-gate reviewed holdout rows: {len(eval_rows)}")


if __name__ == "__main__":
    main()
