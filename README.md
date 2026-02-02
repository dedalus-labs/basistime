# realoj

Bounded-time provider with TrueTime-style intervals.

**realoj** = *real* time + *reloj* (Spanish for clock)

## Where it fits

```mermaid
flowchart LR
    subgraph App["Your Application"]
        TXN[Transaction<br/>Coordinator]
        realoj[realoj]
        TXN --> realoj
    end
    
    realoj -->|now_interval| CB[ClockBound<br/>Daemon]
    CB -->|local IPC| TIME[Time Source<br/>NTP/PTP/VMClock]
    
    style realoj fill:#e3f2fd,stroke:#1565c0,stroke-width:2px
```

## How ClockBound works

```mermaid
sequenceDiagram
    participant App as Your App
    participant realoj as realoj
    participant Daemon as clockbound<br/>daemon
    participant PHC as PHC/NTP

    Note over Daemon,PHC: Daemon polls time source continuously
    PHC->>Daemon: time + error stats
    Daemon->>Daemon: compute ε (error bound)
    Daemon->>Daemon: write interval to local IPC (shm/socket)

    App->>realoj: now_interval()
    realoj->>Daemon: read interval
    Daemon-->>realoj: (time, ε)
    realoj-->>App: [now-ε, now+ε]

    Note over App: True time is in this interval
```

The daemon computes the **clock error bound** (ε):

```
ε = |local_offset| + root_dispersion + (root_delay / 2)
```

Your app reads a pre-computed interval from the daemon via shared memory. No remote calls.

## Commit-Wait

```mermaid
sequenceDiagram
    participant W as Writer
    participant realoj as realoj
    participant R as Reader (anywhere)
    
    W->>W: write data @ commit_ts
    W->>realoj: commit_wait(commit_ts)
    
    loop until earliest > commit_ts
        realoj->>realoj: sleep(10µs)
        realoj->>realoj: check now_interval()
    end
    
    realoj-->>W: done
    W->>W: ack to client
    
    Note over R: Any read starting after ack<br/>is guaranteed to see the write
```

Core primitive for external consistency. Spanner uses TrueTime for this.

## Backends

| Provider | Uncertainty | Use Case |
|----------|-------------|----------|
| `AssumedBound` | Fixed (250ms typical) | Development, portable |
| `ClockBound` | Tens of µs on PHC; ms on NTP | Production |

```rust
use realoj::{AssumedBound, TimeProvider};
use std::time::Duration;

let provider = AssumedBound::new(Duration::from_millis(250));
let reading = provider.now_interval()?;

println!("[{:?}, {:?}]", reading.earliest, reading.latest);
```

## Install

```toml
[dependencies]
realoj = "0.0.1"

# With ClockBound daemon support
realoj = { version = "0.0.1", features = ["clockbound"] }
```

## ClockBound Setup

1. Install the [ClockBound daemon](https://github.com/aws/clock-bound)
2. Point it at a time source (PHC for best accuracy, NTP otherwise)
3. Enable the feature:

```rust
use realoj::clockbound::ClockBound;
use clock_bound::client::ClockBoundClient;
use std::time::Duration;

let client = ClockBoundClient::new()?;

// Strict: fails if clock not synchronized
let provider = ClockBound::new(client, Duration::from_micros(100));

// Lenient: tolerates brief FreeRunning status
let provider = ClockBound::new_lenient(client, Duration::from_micros(100));
```

The provider checks `ClockStatus`:

| Status | Strict | Lenient |
|--------|--------|---------|
| `Synchronized` | OK | OK |
| `FreeRunning` | Error | OK |
| `Disrupted` | Error | Error |
| `Unknown` | Error | Error |

PHC/Time Sync: tens of microseconds uncertainty.
Plain NTP: millisecond-class uncertainty.

## Why Intervals?

| System | Typical ε |
|--------|-----------|
| NTP | 10-100ms |
| ClockBound + PHC | ~40µs |
| Google TrueTime | ~7ms |

ClockBound on PHC is 175x tighter than TrueTime.

## Correctness Sketch

Bounded-time API: `now_interval()` returns `[earliest, latest]` such that for any event `e` at real time `t_abs(e)`:

```
earliest <= t_abs(e) <= latest
```

Helpers: `after(t)` = `now().earliest > t`, `before(t)` = `now().latest < t`.

Two rules give external consistency:

1. **Start rule**: at coordinator receive time `e_server`, pick `s >= now().latest`
2. **Commit-wait**: expose commit only after `after(s)` is true

**Claim**: If T1 commits before T2 starts in real time, then `s1 < s2`.

**Proof**:

1. Commit-wait: before exposing T1, we wait until `now().earliest > s1`. Clock guarantee gives `s1 < t_abs(e_commit1)`.

2. Assumption: `t_abs(e_commit1) < t_abs(e_start2)`.

3. Causality: coordinator receives T2 after client starts it, so `t_abs(e_start2) <= t_abs(e_server2)`.

4. Start rule: at `e_server2`, we pick `s2 >= now().latest`. Clock guarantee gives `t_abs(e_server2) <= s2`.

5. Chain: `s1 < t_abs(e_commit1) < t_abs(e_start2) <= t_abs(e_server2) <= s2`, so `s1 < s2`.

This is the Spanner proof, portable to any backend that upholds the interval guarantee.

## License

MIT
