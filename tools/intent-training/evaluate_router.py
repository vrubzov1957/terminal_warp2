#!/usr/bin/env python3
"""Read-only eval for the shipped family-router artifact."""
from __future__ import annotations
import importlib.util, json, struct
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
TRAINER=ROOT/'tools/intent-training/train_router.py'
spec=importlib.util.spec_from_file_location('nexus_train_router', TRAINER)
module=importlib.util.module_from_spec(spec); spec.loader.exec_module(module)

def load_model(path):
    data=path.read_bytes(); off=8
    if data[:8] != module.MAGIC: raise SystemExit('bad router magic')
    dim,count=struct.unpack_from('<IH',data,off); off+=6; families=[]
    for _ in range(count):
        length=struct.unpack_from('<H',data,off)[0];off+=2
        families.append(data[off:off+length].decode());off+=length
    biases=list(struct.unpack_from(f'<{count}f',data,off));off+=4*count
    weights=[]
    for _ in range(count):
        weights.append(list(struct.unpack_from(f'<{dim}f',data,off)));off+=4*dim
    return families,weights,biases

def rank(text,families,weights,biases):
    logits=module.scores(weights,biases,module.features(text))
    probs=module.softmax(logits)
    return sorted(range(len(families)),key=lambda i:probs[i],reverse=True),probs

def main():
    fam,w,b=load_model(ROOT/'assets/intent/router-v1.bin')
    rows=[json.loads(line) for line in (ROOT/'assets/intent/eval/command-tip-regressions.jsonl').read_text().splitlines() if line]
    wrong=[]
    for row in rows:
        ranking,probs=rank(row['query'],fam,w,b); predicted=fam[ranking[0]]
        if predicted != row['expected_family']:
            wrong.append((row['query'],row['expected_family'],predicted,probs[ranking[0]]))
    print(f'command-tip family regressions: {len(rows)-len(wrong)}/{len(rows)}')
    for item in wrong: print('MISS',item)
    if wrong: raise SystemExit(1)
if __name__=='__main__': main()
