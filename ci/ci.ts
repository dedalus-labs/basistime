//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

import {
  and,
  command,
  eq,
  github,
  job,
  secret,
  stepOutput,
  workflow,
  type GitHubWorkflowStep,
  type WorkflowCommand,
} from '@dedalus-labs/hollywood';

const ubuntu = 'ubuntu-24.04';
const checkoutV7 = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1';
const setupNodeV6 = 'actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38';
const rustCacheV2 = 'Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0';
const installActionV2 = 'taiki-e/install-action@073e1fd0bc889c9aee68dbaaa927cde1b5653a83';
const typosV1 = 'crate-ci/typos@53821664afd79bb88fcdd22fdc2f49d8d3f6cac9';
const createAppTokenV3 = 'actions/create-github-app-token@bcd2ba49218906704ab6c1aa796996da409d3eb1';
const cratesIoAuthV1 = 'rust-lang/crates-io-auth-action@3268eb413133e2960fa4ae0e963ca76380c54cd9';
const releasePleaseV4 =
  'googleapis/release-please-action@5c625bfb5d1ff62eadeeb3772007f7f66fdcf071';

function run(file: string, ...args: readonly string[]): WorkflowCommand {
  return command({file, args});
}

function cargo(...args: readonly string[]): WorkflowCommand {
  return run('cargo', ...args);
}

function checkout(fetchDepth = 1): GitHubWorkflowStep {
  return {uses: checkoutV7, with: {'persist-credentials': false, 'fetch-depth': fetchDepth}};
}

const cindClientId = 'Iv23liigdxfN3O2wW4Of';

const released = eq(stepOutput('release-please', 'release_created'), 'true');

export default workflow({
  name: 'CI',
  on: {
    push: {branches: ['main']},
    pull_request: {},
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
          run: cargo(
            'test',
            '--locked',
            '-p',
            'basistime-host-tests',
            '--test',
            'ntp',
            '--',
            '--nocapture',
          ),
        },
      ],
    }),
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
      needs: ['rust', 'host', 'meta'],
      if: and(eq(github.eventName, 'push'), eq(github.ref, 'refs/heads/main')),
      // The environment admits only main and holds the cind-bot key, so a fork or a
      // pull request can never mint a token from it.
      environment: 'release',
      // id-token lets crates.io trust this workflow without a stored token.
      permissions: {contents: 'write', 'pull-requests': 'write', 'id-token': 'write'},
      steps: [
        // A release PR opened with the workflow's own token starts no workflows, so
        // release-please acts as cind-bot and its release PRs run CI before they merge.
        {
          id: 'cind-token',
          uses: createAppTokenV3,
          with: {
            'client-id': cindClientId,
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
        {if: released, uses: checkoutV7, with: {'persist-credentials': false}},
        {if: released, run: run('rustup', 'toolchain', 'install')},
        {id: 'crates-io', if: released, uses: cratesIoAuthV1},
        {
          name: 'Publish to crates.io',
          if: released,
          run: cargo('publish', '--locked'),
          env: {CARGO_REGISTRY_TOKEN: stepOutput('crates-io', 'token')},
        },
      ],
    }),
  },
});
