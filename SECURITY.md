# Security Policy

## Reporting Vulnerabilities

**Do not open public issues for security vulnerabilities.**

Email security reports to: [security@dedaluslabs.ai](mailto:security@dedaluslabs.ai)

Include:

- Description of the vulnerability
- Steps to reproduce
- Potential impact
- Suggested fix (if any)

We will acknowledge within 48 hours and provide a detailed response within 7 days.

## Supported Versions

| Version | Supported |
|---------|-----------|
| 0.x     | ✅ Active development |

## Security Model

`realoj` provides **bounded time intervals**, not cryptographic security. However:

### What We Guarantee

- Correct interval computation from time sources
- Proper error propagation when sources are unhealthy
- No information leakage about internal state

### What We Don't Guarantee

- Clock accuracy (that's your time source's job)
- Resistance to malicious time sources
- Protection against kernel-level attacks on `SystemTime`

### Usage Notes

- **ClockBound backend**: Relies on the daemon being correctly configured. A compromised or misconfigured daemon will produce incorrect intervals.
- **AssumedBound backend**: Correctness depends entirely on your choice of `max_offset`. If your actual clock drift exceeds this, invariants break silently.

## Disclosure Policy

We follow coordinated disclosure:

1. Reporter submits vulnerability privately
2. We acknowledge within 48 hours
3. We develop and test fix
4. We release fix and credit reporter
5. Public disclosure after 90 days or when fix is deployed

## Contact

- Security issues: [security@dedaluslabs.ai](mailto:security@dedaluslabs.ai)
- General questions: [oss@dedaluslabs.ai](mailto:oss@dedaluslabs.ai)
