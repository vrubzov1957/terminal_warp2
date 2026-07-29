# Fuzzing

Install `cargo-fuzz`, then run:

```bash
cargo fuzz run projection_bytes
cargo fuzz run path_tokenizer
```

Additional targets should cover history query/redaction, completion normalization, shell quoting, Git parser, picker actions and generation transitions.
