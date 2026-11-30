//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

import {
  and,
  command,
  eq,
  format,
  github,
  job,
  matrix,
  needsOutput,
  secret,
  stepOutput,
  unsafeShell,
  workflow,
  type GitHubWorkflowStep,
  type WorkflowCommand,
} from '@dedalus-labs/hollywood';

const ubuntu = 'ubuntu-24.04';
const checkoutV7 = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1';
const setupNodeV6 = 'actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38';
const setupGoV7 = 'actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5';
const setupUvV10 = 'astral-sh/setup-uv@1db35dd8eee11c5894872e0b383ae6c406cf738d';
const rustCacheV2 = 'Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0';
const installActionV2 = 'taiki-e/install-action@073e1fd0bc889c9aee68dbaaa927cde1b5653a83';
const typosV1 = 'crate-ci/typos@53821664afd79bb88fcdd22fdc2f49d8d3f6cac9';
const createAppTokenV3 =
  'actions/create-github-app-token@bcd2ba49218906704ab6c1aa796996da409d3eb1';
const cratesIoAuthV1 = 'rust-lang/crates-io-auth-action@3268eb413133e2960fa4ae0e963ca76380c54cd9';
const releasePleaseV4 =
  'googleapis/release-please-action@5c625bfb5d1ff62eadeeb3772007f7f66fdcf071';
const uploadArtifactV7 = 'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9';
const downloadArtifactV8 = 'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333';
// Matches cargo-dist-version in dist-workspace.toml.
const dist = 'cargo-dist@0.34.0';
const cbindgen = 'cbindgen@0.29.4';

function run(file: string, ...args: readonly string[]): WorkflowCommand {
  return command({file, args});
}

function cargo(...args: readonly string[]): WorkflowCommand {
  return run('cargo', ...args);
}

function checkout(fetchDepth = 1): GitHubWorkflowStep {
  return {uses: checkoutV7, with: {'persist-credentials': false, 'fetch-depth': fetchDepth}};
}

const releaseTag = needsOutput<string>('release', 'tag');
const released = eq(stepOutput('release-please', 'release_created'), 'true');
const target = matrix<string>('target');
const distDir = 'target/distrib';

/** Each target builds natively on its own runner, so no job cross-compiles. */
const nativeTargets = [
  {target: 'x86_64-unknown-linux-gnu', runner: ubuntu},
  {target: 'aarch64-unknown-linux-gnu', runner: 'ubuntu-24.04-arm'},
  {target: 'aarch64-apple-darwin', runner: 'macos-15'},
];

/** Builds and tests the C, Python, Node and Go bindings against the Assumed provider. */
const bindings = job({
  name: format('Bindings ({0})', target),
  'runs-on': matrix<string>('runner'),
  strategy: {matrix: {include: nativeTargets}},
  steps: [
    checkout(),
    {run: run('rustup', 'toolchain', 'install')},
    {uses: rustCacheV2},
    {uses: installActionV2, with: {tool: cbindgen}},
    {name: 'C library', run: cargo('build', '--release', '--locked', '-p', 'basistime-ffi')},
    {
      name: 'C header',
      run: run('cbindgen', '--config', 'ffi/cbindgen.toml', '--crate', 'basistime-ffi',
        '--output', 'ffi/include/basistime.h', 'ffi'),
    },
    // Go builds from its own module directory, so it carries a copy of the header.
    {run: run('cp', 'ffi/include/basistime.h', 'go/basistime.h')},
    {name: 'Generated header', run: run('git', 'diff', '--exit-code', '--', 'ffi/include', 'go')},
    {name: 'C ABI tests', run: cargo('test', '--locked', '-p', 'basistime-ffi')},
    {uses: setupUvV10},
    {
      name: 'Python wheel',
      run: run('uvx', 'maturin@1.16.0', 'build', '--release', '--locked', '-o', '../target/wheels'),
      'working-directory': 'python',
    },
    {
      name: 'Python tests',
      shell: 'bash',
      // The wheel's file name carries the platform tag, so the shell expands it. The
      // environment lives in the runner's temporary directory, which no cache restores.
      run: unsafeShell(
        'uv venv "$RUNNER_TEMP/pyenv" && uv pip install --python "$RUNNER_TEMP/pyenv/bin/python" ../target/wheels/basistime-*.whl && "$RUNNER_TEMP/pyenv/bin/python" -m unittest -v tests/test_basistime.py',
      ),
      'working-directory': 'python',
    },
    {uses: setupNodeV6, with: {'node-version': 24}},
    {run: run('npm', 'ci', '--no-audit', '--no-fund'), 'working-directory': 'node'},
    {name: 'Node addon', run: run('npm', 'run', 'build'), 'working-directory': 'node'},
    {name: 'Generated loader', run: run('git', 'diff', '--exit-code', '--', 'node/index.js', 'node/index.d.ts')},
    {name: 'Node tests', run: run('npm', 'test'), 'working-directory': 'node'},
    {uses: setupGoV7, with: {'go-version-file': 'go/go.mod', cache: false}},
    // Only the static library goes on the link path, so the test binary needs no loader path.
    {run: run('mkdir', '-p', 'target/static')},
    {run: run('cp', 'target/release/libbasistime.a', 'target/static/')},
    {name: 'Go vet', run: run('go', 'vet', './...'), 'working-directory': 'go'},
    {
      name: 'Go tests',
      shell: 'bash',
      // cgo hands the library path to a linker that runs elsewhere, so it must be absolute.
      run: unsafeShell(
        'CGO_LDFLAGS="-L$PWD/../target/static" go test -count=1 -bench=. -benchtime=200000x ./...',
      ),
      'working-directory': 'go',
    },
  ],
});

/** Builds the CLI archive with dist and the bindings for one target, and attaches them. */
const binaries = job({
  name: format('Binaries ({0})', target),
  'runs-on': matrix<string>('runner'),
  needs: ['release'],
  if: eq(needsOutput('release', 'created'), 'true'),
  permissions: {contents: 'write'},
  strategy: {matrix: {include: nativeTargets}},
  steps: [
    checkout(),
    {uses: installActionV2, with: {tool: dist}},
    {run: run('rustup', 'toolchain', 'install')},
    {uses: setupUvV10},
    {uses: setupNodeV6, with: {'node-version': 24}},
    {
      name: 'Archive',
      env: {TARGET: target, TAG: releaseTag},
      shell: 'bash',
      // The installer job merges every target's manifest to write the installer and sha256.sum.
      run: unsafeShell(
        'dist build --artifacts=local --target="$TARGET" --tag="$TAG" --output-format=json > "$TARGET-dist-manifest.json"',
      ),
    },
    {
      uses: uploadArtifactV7,
      with: {name: format('manifest-{0}', target), path: format('{0}-dist-manifest.json', target)},
    },
    {name: 'Bindings', env: {TARGET: target}, run: run('ci/package-bindings.sh')},
    {
      name: 'Upload',
      env: {GH_TOKEN: github.token, TAG: releaseTag, TARGET: target},
      shell: 'bash',
      // The wheel's file name carries the platform tag, so the shell expands it.
      run: unsafeShell(
        'cd target/distrib && gh release upload "$TAG" "basistime-$TARGET.tar.xz" "basistime-$TARGET.tar.xz.sha256" "basistime-ffi-$TARGET.tar.xz" "basistime-ffi-$TARGET.tar.xz.sha256" basistime-*.whl basistime-*.whl.sha256 "basistime-node-$TARGET.tgz" "basistime-node-$TARGET.tgz.sha256"',
      ),
    },
  ],
});

/** Writes the shell installer and sha256.sum from every target's manifest. */
const installer = job({
  name: 'Installer',
  'runs-on': ubuntu,
  needs: ['release', 'binaries'],
  permissions: {contents: 'write'},
  steps: [
    checkout(),
    {uses: installActionV2, with: {tool: dist}},
    {
      uses: downloadArtifactV8,
      with: {pattern: 'manifest-*', path: distDir, 'merge-multiple': true},
    },
    {name: 'Installer', run: run('dist', 'build', '--artifacts=global', format('--tag={0}', releaseTag))},
    {
      name: 'Upload',
      env: {GH_TOKEN: github.token},
      run: run(
        'gh',
        'release',
        'upload',
        releaseTag,
        `${distDir}/basistime-installer.sh`,
        `${distDir}/sha256.sum`,
      ),
    },
  ],
});

/** Verifies every push and pull request, and cuts releases from main. */
export const release = workflow({
  name: 'Release',
  on: {
    push: {branches: ['main']},
    pull_request: {},
  },
  concurrency: {
    group: format('{0}-{1}', github.workflow, github.ref),
    'cancel-in-progress': false,
  },
  permissions: {contents: 'read'},
  jobs: {
    rust: job({
      name: 'Rust',
      'runs-on': ubuntu,
      steps: [
        checkout(),
        // Installs the toolchain rust-toolchain.toml pins.
        {run: run('rustup', 'toolchain', 'install')},
        {uses: rustCacheV2},
        {name: 'Format', run: cargo('fmt', '--all', '--', '--check')},
        {
          name: 'Lint',
          run: cargo('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'),
        },
        {name: 'Test', run: cargo('test', '--locked')},
        {name: 'Docs', run: cargo('doc', '--no-deps', '--locked')},
        {name: 'Package', run: cargo('publish', '--dry-run', '--locked')},
        {uses: installActionV2, with: {tool: 'cargo-deny'}},
        {name: 'Dependencies', run: cargo('deny', 'check')},
        {name: 'Spelling', uses: typosV1, with: {config: 'typos.toml'}},
        {name: 'License headers', run: run('ci/check-headers.sh')},
      ],
    }),
    // The runner gets a real chronyd, so the Ntp provider reads a live source on every
    // change instead of only its fakes.
    host: job({
      name: 'Host sources',
      'runs-on': ubuntu,
      steps: [
        checkout(),
        {run: run('rustup', 'toolchain', 'install')},
        {uses: rustCacheV2},
        {run: run('sudo', 'apt-get', 'update', '-qq')},
        {run: run('sudo', 'apt-get', 'install', '--yes', '-qq', 'chrony')},
        {name: 'Follow network time only', run: run('sudo', 'ci/chrony-network.sh')},
        {name: 'Wait for chronyd to synchronize', run: run('chronyc', 'waitsync', '30', '0.1')},
        {name: 'Tracking report', run: run('chronyc', 'tracking')},
        {
          name: 'Ntp against chronyd',
          run: cargo('test', '--locked', '-p', 'basistime-host-tests', '--test', 'ntp', '--',
            '--nocapture'),
        },
      ],
    }),
    bindings,
    // Every mutant of a changed line must fail a test, so a change brings the
    // tests that prove it.
    mutants: job({
      name: 'Mutants',
      if: "github.event_name == 'pull_request'",
      'runs-on': ubuntu,
      steps: [
        checkout(0),
        {run: run('rustup', 'toolchain', 'install')},
        {uses: rustCacheV2},
        {uses: installActionV2, with: {tool: 'cargo-mutants'}},
        {name: 'Mutate changed lines', run: run('ci/mutants.sh', 'origin/main')},
      ],
    }),
    meta: job({
      name: 'Workflows and commits',
      'runs-on': ubuntu,
      steps: [
        // commitlint reads the pull request's commits from history.
        checkout(0),
        {uses: setupNodeV6, with: {'node-version': 24}},
        {run: run('npm', 'ci')},
        {name: 'Workflows', run: run('npm', 'run', 'check:workflows')},
        {
          name: 'Commits',
          if: eq(github.eventName, 'pull_request'),
          // On the pull request's merge commit, the first parent is the base.
          run: run('npx', 'commitlint', '--from', 'HEAD^1', '--to', 'HEAD', '--verbose'),
        },
      ],
    }),
    release: job({
      name: 'Release',
      'runs-on': ubuntu,
      needs: ['rust', 'host', 'bindings', 'meta'],
      if: and(eq(github.eventName, 'push'), eq(github.ref, 'refs/heads/main')),
      // The environment admits only main and holds the cind-bot key, so a fork or a
      // pull request can never mint a token from it.
      environment: 'release',
      // id-token lets crates.io trust this workflow without a stored token.
      permissions: {contents: 'write', 'pull-requests': 'write', 'id-token': 'write'},
      outputs: {
        created: stepOutput('release-please', 'release_created'),
        tag: stepOutput('release-please', 'tag_name'),
      },
      steps: [
        // A release PR opened with the workflow's own token starts no workflows, so
        // release-please acts as cind-bot and its release PRs run CI before they merge.
        {
          id: 'cind-token',
          uses: createAppTokenV3,
          with: {
            'app-id': '2516169',
            'private-key': secret('CIND_BOT_APP_PRIVATE_KEY'),
            'permission-contents': 'write',
            'permission-issues': 'write',
            'permission-metadata': 'read',
            'permission-pull-requests': 'write',
          },
        },
        {
          id: 'release-please',
          uses: releasePleaseV4,
          with: {token: stepOutput('cind-token', 'token')},
        },
        // Go resolves a module in go/ only from tags prefixed with its directory.
        {
          name: 'Go module tag',
          if: released,
          env: {GH_TOKEN: stepOutput('cind-token', 'token')},
          run: run(
            'gh',
            'api',
            '--method=POST',
            format('repos/{0}/git/refs', github.repository),
            format('--raw-field=ref=refs/tags/go/{0}', stepOutput('release-please', 'tag_name')),
            format('--raw-field=sha={0}', github.sha),
          ),
        },
        {if: released, uses: checkoutV7, with: {'persist-credentials': false}},
        {if: released, run: run('rustup', 'toolchain', 'install')},
        {id: 'crates-io', if: released, uses: cratesIoAuthV1},
        {
          name: 'Publish to crates.io',
          if: released,
          run: cargo('publish', '--locked', '-p', 'basistime'),
          env: {CARGO_REGISTRY_TOKEN: stepOutput('crates-io', 'token')},
        },
      ],
    }),
    binaries,
    installer,
  },
});
