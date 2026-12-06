Milestone: M1 | Status: IN PROGRESS (code & CI green on run 47629881916; awaiting manual checks M1-01..M1-07 & memory budget decision)
Last action: Implemented M1-A1..M1-A6, verified CI run 47629881916 green (3m22s), measured idle process tree (308.01 MB WS / 127.54 MB Private)
Next action: Wait for user to verify M1-01..M1-07 using dist-bin/src-tauri/target/release/mini-jarvis.exe, decide on WebView2 vs native layered mascot, and say "next" for M2
Blockers: Idle WorkingSet (308.01 MB) exceeds 150 MB target due to 6 msedgewebview2.exe child processes
Waiting on user: Verify M1-01..M1-07 locally, choose Option A (keep WebView2 mascot) or Option B (native layered window for mascot), then say "next"
