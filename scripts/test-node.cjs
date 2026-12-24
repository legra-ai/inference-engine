const {test} = require('node:test');
const assert = require('node:assert/strict');
const engine = require(process.env.INFERENCE_ENGINE_PACKAGE || '..');
test('native rules and explicit exclusions', () => {
  assert.ok(engine.profiles().includes('rdfs-core'));
  const profile = engine.compileProfile('rdfs-core');
  assert.equal(profile.program.rules.length, 14);
  assert.ok(profile.exclusions.length);
  assert.match(engine.version(), /^(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}$/);
});
test('complete RDFS closure through the profile and the native CLI', () => {
  const {join, dirname} = require('node:path');
  const {spawnSync} = require('node:child_process');
  assert.ok(engine.profiles().includes('rdfs'));
  assert.equal(engine.compileProfile('rdfs').program.rules.length, 71);
  const modulePath = require.resolve(process.env.INFERENCE_ENGINE_PACKAGE || '..');
  for (const [text, options, status] of [['300', [], 0], ['300', ['--strict'], 1], ['30', ['--strict'], 0]]) {
    const result = spawnSync(process.execPath, [join(dirname(modulePath), 'cli.cjs'), ...options], {
      encoding: 'utf8', input: `<urn:s> <urn:p> "${text}"^^<http://www.w3.org/2001/XMLSchema#byte> .\n`, timeout: 30000,
    });
    assert.equal(result.status, status, result.stderr);
    assert.equal(result.stderr.includes('1 data quality finding;'), text === '300' && status === 0);
    assert.equal(result.stdout.includes('shacl#ValidationReport'), status === 0);
    assert.equal(result.stdout.includes('shacl#ValidationResult'), text === '300' && status === 0);
  }
});
test('rule sets and the default', () => {
  assert.deepEqual(engine.defaultRuleSets(), ['rdfs', 'owl-relational', 'owl-equality', 'owl-consistency', 'owl-lists']);
  for (const name of ['rdfs', 'rdfs-core', 'owl-relational', 'owl-equality', 'owl-consistency', 'owl-lists']) assert.ok(engine.ruleSets().includes(name));
  assert.ok(engine.ruleSets().includes('owl2-rl'));
  assert.ok(!engine.ruleSets().includes('owl-horst'));
});
test('OWL 2 RL has a name, and an unsupported profile fails', () => {
  const profile = engine.compileProfile('owl2-rl');
  assert.equal(profile.preset, 'owl2-rl');
  assert.ok(profile.exclusions.length > 0);
  assert.throws(() => engine.compileProfile('owl-horst'));
});

test('installed native CLI infers RDF through its bin entry', () => {
  const {mkdtempSync, writeFileSync, rmSync} = require('node:fs');
  const {tmpdir} = require('node:os');
  const {join, dirname} = require('node:path');
  const {spawnSync} = require('node:child_process');
  const directory = mkdtempSync(join(tmpdir(), 'inference-cli-'));
  try {
    const input = join(directory, 'input.ttl');
    writeFileSync(input, '<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .\n<urn:Fido> a <urn:Dog> .');
    const modulePath = require.resolve(process.env.INFERENCE_ENGINE_PACKAGE || '..');
    const metadata = require(join(dirname(modulePath), 'package.json'));
    assert.equal(metadata.bin['inference-engine'], 'cli.cjs');
    const result = spawnSync(process.execPath, [join(dirname(modulePath), 'cli.cjs'), '--rules', 'rdfs-subclass', input], {encoding: 'utf8', cwd: directory});
    assert.equal(result.status, 0, result.stderr);
    assert.ok(result.stdout.includes('<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> .'));
  } finally { rmSync(directory, {recursive: true, force: true}); }
});

test('installed native CLI accepts bare Unix pipes with optional buffering', () => {
  const {join, dirname} = require('node:path');
  const {spawnSync} = require('node:child_process');
  const modulePath = require.resolve(process.env.INFERENCE_ENGINE_PACKAGE || '..');
  for (const args of [[], ['--buffer-output']]) {
    const result = spawnSync(process.execPath, [join(dirname(modulePath), 'cli.cjs'), ...args], {
      encoding: 'utf8', input: '<urn:s> <urn:p> "literal" .\n', timeout: 10000,
    });
    assert.equal(result.status, 0, result.stderr);
    assert.ok(result.stdout.includes('<urn:s> <urn:p> "literal" .'));
    assert.ok(result.stderr.includes('rules=rdfs,owl-relational,owl-equality,owl-consistency,owl-lists;'));
  }
});

test('installed native CLI records paths only when asked for', () => {
  const {mkdtempSync, writeFileSync, rmSync, realpathSync} = require('node:fs');
  const {tmpdir} = require('node:os');
  const {join, dirname} = require('node:path');
  const {spawnSync} = require('node:child_process');
  const directory = realpathSync(mkdtempSync(join(tmpdir(), 'inference-paths-')));
  try {
    const input = join(directory, 'input.ttl');
    writeFileSync(input, '<urn:a> <urn:p> <urn:b> .\n');
    const modulePath = require.resolve(process.env.INFERENCE_ENGINE_PACKAGE || '..');
    const run = (options) => spawnSync(process.execPath, [join(dirname(modulePath), 'cli.cjs'), '--rules', 'rdfs-core', ...options, input], {encoding: 'utf8', cwd: directory});
    const plain = run([]);
    assert.equal(plain.status, 0, plain.stderr);
    assert.ok(!plain.stdout.includes(directory));
    assert.ok(!plain.stdout.includes('prov#atLocation'));
    const hashed = run(['--record-paths=hash']);
    assert.equal(hashed.status, 0, hashed.stderr);
    assert.ok(!hashed.stdout.includes(directory));
    assert.ok(hashed.stdout.includes('prov#atLocation> <urn:uuid:'));
    const full = run(['--record-paths']);
    assert.equal(full.status, 0, full.stderr);
    assert.ok(full.stdout.includes('prov#atLocation> <file://'));
    assert.notEqual(run(['--record-paths=partial']).status, 0);
  } finally { rmSync(directory, {recursive: true, force: true}); }
});
