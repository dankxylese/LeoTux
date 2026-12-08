// The entries of `by_hash::LEAVES_AT_KILLS`: data only, read by the code there (which says what
// an entry means); not part of the translator's identity (`crate::sources`): each
// program's cache key takes what applies to it (`crate::emit::rules_for`).
&[
    // Five pixel programs device-removal reports name, each with the report behind it: a
    // program whose killed lanes go on with their quad (its kill asks the quad's four lanes,
    // `isHelperLane` and four `quadReadLaneAt`) is translated with them leaving at the kill
    // instead (`structure::without_live_quads`). On AMD cards under Windows the first form
    // removed the device seconds into the world (0x887A0006, a page fault inside no
    // allocation, exit -2005270523; larp issues 353 and 430), and each of these did it alone.
    // larp-amd `1b44bb3` (the first three), `a36fdaf` (the last two). The list is learned
    // evidence about devices, not a proof about ours: it is taken by default on a Windows AMD
    // host only (`emit::NoLiveQuads`), where those reports are from.
    0x35df_f737_5942_8365, // larp-amd 476 and 479, RX 9000
    0x43fc_2af1_f709_20f1, // larp 353 and 430
    0x59b1_ba49_4f18_c894, // larp-amd 119, RX 6600
    0xb375_6505_5f2f_7d3b, // larp-amd 493 and 526, RX 7000
    0xc10e_7d95_d826_6d2a, // larp 353 and 430
]
