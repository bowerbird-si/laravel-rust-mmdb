<?php

declare(strict_types=1);

/**
 * Black-box PHP conformance fixture generator for laravel-rust-mmdb / laravel-go-mmdb.
 *
 * Calls maxmind-db/reader v1.15.0 exclusively through its public API against synthetic
 * .mmdb files built by build_mmdbs.php, writing deterministic JSON fixtures to
 * conformance/fixtures/.
 */

require_once __DIR__ . '/vendor/autoload.php';
require_once __DIR__ . '/build_mmdbs.php';

use Composer\InstalledVersions;
use MaxMind\Db\Reader;
use MaxMind\Db\Reader\InvalidDatabaseException;
use MaxMind\Db\Reader\Metadata;
use MaxMind\Db\Reader\UnsupportedPlatformException;

$repoRoot = dirname(__DIR__, 2);
$casesDir = $repoRoot . '/conformance/cases';
$fixturesDir = $repoRoot . '/conformance/fixtures';
$dbsDir = $fixturesDir . '/dbs';

// Clean and regenerate synthetic .mmdb files deterministically.
if (is_dir($dbsDir)) {
    foreach (glob($dbsDir . '/*.mmdb') ?: [] as $old) {
        unlink($old);
    }
}
$generatedDbs = buildAllSyntheticMmdbs($dbsDir);

// Remove stale fixture JSONs before regenerating.
foreach (glob($fixturesDir . '/*.json') ?: [] as $oldJson) {
    unlink($oldJson);
}

$generatedBy = [
    'format_version' => 1,
    'generator' => 'conformance/php/generate.php',
    'php' => PHP_VERSION,
    'packages' => [
        'maxmind-db/reader' => InstalledVersions::getPrettyVersion('maxmind-db/reader') ?? 'unknown',
    ],
    'extensions' => [
        'gmp' => phpversion('gmp') ?: 'absent',
        'maxminddb' => extension_loaded('maxminddb') ? (phpversion('maxminddb') ?: 'loaded') : 'absent',
    ],
];

if (extension_loaded('maxminddb')) {
    fwrite(STDERR, "ERROR: ext-maxminddb C extension must not be loaded; pure PHP oracle is normative.\n");
    exit(1);
}

/**
 * Recursively normalize a PHP value for deterministic JSON output.
 *
 * @param list<string> $bytesFields map keys whose string values represent MMDB raw bytes
 */
function normalizeValue(mixed $value, array $bytesFields = [], ?string $currentKey = null): mixed
{
    if ($value === null || is_bool($value) || is_int($value)) {
        return $value;
    }
    if (is_float($value)) {
        if (is_nan($value)) {
            return ['$float' => 'NaN'];
        }
        if (is_infinite($value)) {
            return ['$float' => $value > 0 ? 'Inf' : '-Inf'];
        }
        return $value;
    }
    if (is_string($value)) {
        if ($currentKey !== null && in_array($currentKey, $bytesFields, true)) {
            return ['$bytes_hex' => bin2hex($value)];
        }
        return $value;
    }
    if (is_array($value)) {
        if ($value === []) {
            return [];
        }
        if (array_is_list($value)) {
            return array_map(
                static fn (mixed $item): mixed => normalizeValue($item, $bytesFields, null),
                $value
            );
        }
        ksort($value, SORT_STRING);
        $out = [];
        foreach ($value as $k => $v) {
            $ks = (string) $k;
            $out[$ks] = normalizeValue($v, $bytesFields, $ks);
        }
        return $out;
    }
    throw new RuntimeException('Unexpected PHP value type: ' . get_debug_type($value));
}

function normalizeMetadata(Metadata $m): array
{
    $desc = $m->description;
    ksort($desc, SORT_STRING);
    return [
        'binary_format_major_version' => $m->binaryFormatMajorVersion,
        'binary_format_minor_version' => $m->binaryFormatMinorVersion,
        'build_epoch' => (string) $m->buildEpoch,
        'database_type' => $m->databaseType,
        'description' => $desc === [] ? new stdClass() : $desc,
        'ip_version' => $m->ipVersion,
        'languages' => array_values($m->languages),
        'node_byte_size' => $m->nodeByteSize,
        'node_count' => $m->nodeCount,
        'record_size' => $m->recordSize,
        'search_tree_size' => $m->searchTreeSize,
    ];
}

function classifyError(Throwable $e): array
{
    $category = match (true) {
        $e instanceof InvalidDatabaseException => 'invalid_database',
        $e instanceof UnsupportedPlatformException => 'unsupported_platform',
        $e instanceof BadMethodCallException => 'closed_reader',
        $e instanceof InvalidArgumentException => 'invalid_argument',
        // inet_pton() rejects a NUL byte with a ValueError before the reader can throw its own exception.
        $e instanceof ValueError => 'invalid_argument',
        default => 'other_error',
    };

    // Strip host-specific absolute paths so fixture messages are deterministic across machines.
    $msg = preg_replace('#/[^\s")]+/conformance/fixtures/dbs/#', 'dbs/', $e->getMessage()) ?? $e->getMessage();
    $msg = preg_replace('#/[^\s")]+/conformance/fixtures/dbs#', 'dbs', $msg) ?? $msg;

    return [
        'status' => 'error',
        'error_class' => $e::class,
        'error_category' => $category,
        'message' => $msg,
    ];
}

function runCase(array $case, string $dbsDir): array
{
    $op = $case['op'];
    $dbPath = $case['db'] === '.' ? $dbsDir : ($dbsDir . '/' . $case['db']);
    $bytesFields = $case['bytes_fields'] ?? [];

    try {
        switch ($op) {
            case 'open_and_metadata':
                $reader = new Reader($dbPath);
                try {
                    $meta = normalizeMetadata($reader->metadata());
                } finally {
                    $reader->close();
                }
                return ['status' => 'ok', 'metadata' => $meta];

            case 'open_and_metadata_type_hex':
                // For a database_type that is not valid UTF-8, which JSON cannot carry as a string.
                $reader = new Reader($dbPath);
                try {
                    $meta = $reader->metadata();
                } finally {
                    $reader->close();
                }
                return ['status' => 'ok', 'database_type_hex' => bin2hex($meta->databaseType)];

            case 'open_missing_file':
            case 'open_directory':
                $reader = new Reader($dbPath);
                $reader->close();
                return ['status' => 'ok'];

            case 'get':
                $reader = new Reader($dbPath);
                try {
                    $rec = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                return ['status' => 'ok', 'record' => normalizeValue($rec, $bytesFields)];

            case 'get_with_prefix_len':
                $reader = new Reader($dbPath);
                try {
                    [$rec, $prefixLen] = $reader->getWithPrefixLen($case['ip']);
                } finally {
                    $reader->close();
                }
                return [
                    'status' => 'ok',
                    'record' => normalizeValue($rec, $bytesFields),
                    'prefix_len' => $prefixLen,
                ];

            case 'get_extended_sizes_summary':
                $reader = new Reader($dbPath);
                try {
                    $rec = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                if (!is_array($rec)) {
                    throw new RuntimeException('Expected map for extended sizes');
                }
                return [
                    'status' => 'ok',
                    'summary' => [
                        'arr_32_len' => count($rec['arr_32']),
                        'arr_32_first' => $rec['arr_32'][0],
                        'arr_32_last' => $rec['arr_32'][31],
                        'bytes_300_len' => strlen($rec['bytes_300']),
                        'bytes_300_sha256' => hash('sha256', $rec['bytes_300']),
                        'map_30_len' => count($rec['map_30']),
                        'map_30_k00' => $rec['map_30']['k00'],
                        'map_30_k29' => $rec['map_30']['k29'],
                        'str_28_len' => strlen($rec['str_28']),
                        'str_29_len' => strlen($rec['str_29']),
                        'str_284_len' => strlen($rec['str_284']),
                        'str_285_len' => strlen($rec['str_285']),
                        'str_65821_len' => strlen($rec['str_65821']),
                        'str_65821_sha256' => hash('sha256', $rec['str_65821']),
                    ],
                ];

            case 'get_map_summary':
                $reader = new Reader($dbPath);
                try {
                    $rec = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                if (!is_array($rec)) {
                    throw new RuntimeException('Expected map for map summary');
                }
                $keys = array_keys($rec);
                return [
                    'status' => 'ok',
                    'summary' => [
                        'len' => count($rec),
                        'first_key' => $keys[0],
                        'first_value' => $rec[$keys[0]],
                        'last_key' => $keys[count($keys) - 1],
                        'last_value' => $rec[$keys[count($keys) - 1]],
                    ],
                ];

            case 'get_nested_array_depth':
                $reader = new Reader($dbPath);
                try {
                    $rec = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                $depth = 0;
                $cur = $rec;
                while (is_array($cur) && count($cur) === 1) {
                    ++$depth;
                    $cur = $cur[0];
                }
                return [
                    'status' => 'ok',
                    'summary' => [
                        'array_depth' => $depth,
                        'leaf' => $cur,
                    ],
                ];

            case 'get_array_limit_ok':
                $reader = new Reader($dbPath);
                try {
                    $first = $reader->get($case['ip']);
                    $second = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                return [
                    'status' => 'ok',
                    'summary' => [
                        'first_len' => count($first),
                        'second_len' => count($second),
                        'equal' => $first === $second,
                        'first_elem' => $first[0],
                        'last_elem' => $first[count($first) - 1],
                    ],
                ];

            case 'error_then_array_limit_ok':
                $reader = new Reader($dbPath);
                try {
                    $firstError = null;
                    try {
                        $reader->get($case['error_ip']);
                    } catch (Throwable $e) {
                        $firstError = classifyError($e);
                    }
                    $ok = $reader->get($case['ok_ip']);
                } finally {
                    $reader->close();
                }
                return [
                    'status' => 'ok',
                    'first_error' => $firstError,
                    'second_summary' => [
                        'len' => count($ok),
                        'first_elem' => $ok[0],
                        'last_elem' => $ok[count($ok) - 1],
                    ],
                ];

            case 'get_payload_limit_ok':
                $reader = new Reader($dbPath);
                try {
                    $rec = $reader->get($case['ip']);
                } finally {
                    $reader->close();
                }
                $totalBytes = 0;
                foreach ($rec as $s) {
                    $totalBytes += strlen($s);
                }
                return [
                    'status' => 'ok',
                    'summary' => [
                        'array_len' => count($rec),
                        'total_bytes' => $totalBytes,
                        'first_len' => strlen($rec[0]),
                        'last_len' => strlen($rec[count($rec) - 1]),
                    ],
                ];

            case 'error_then_payload_limit_ok':
                $reader = new Reader($dbPath);
                try {
                    $firstError = null;
                    try {
                        $reader->get($case['error_ip']);
                    } catch (Throwable $e) {
                        $firstError = classifyError($e);
                    }
                    $ok = $reader->get($case['ok_ip']);
                } finally {
                    $reader->close();
                }
                $totalBytes = 0;
                foreach ($ok as $s) {
                    $totalBytes += strlen($s);
                }
                return [
                    'status' => 'ok',
                    'first_error' => $firstError,
                    'second_summary' => [
                        'array_len' => count($ok),
                        'total_bytes' => $totalBytes,
                    ],
                ];

            case 'close_then_get':
                $reader = new Reader($dbPath);
                $reader->close();
                $reader->get($case['ip']);
                return ['status' => 'ok'];

            case 'close_then_metadata':
                $reader = new Reader($dbPath);
                $reader->close();
                $reader->metadata();
                return ['status' => 'ok'];

            case 'double_close':
                $reader = new Reader($dbPath);
                $reader->close();
                $reader->close();
                return ['status' => 'ok'];

            default:
                throw new RuntimeException("Unknown conformance op: {$op}");
        }
    } catch (Throwable $e) {
        return classifyError($e);
    }
}

$caseFiles = glob($casesDir . '/*.json') ?: [];
sort($caseFiles);

$manifestFiles = [];
$totalCases = 0;

foreach ($caseFiles as $caseFile) {
    $raw = file_get_contents($caseFile);
    if ($raw === false) {
        throw new RuntimeException("Cannot read {$caseFile}");
    }
    $spec = json_decode($raw, true, 512, JSON_THROW_ON_ERROR);
    $group = $spec['group'];
    $outCases = [];

    foreach ($spec['cases'] as $case) {
        $expected = runCase($case, $dbsDir);
        $entry = [
            'id' => $case['id'],
            'ability' => $case['ability'],
            'op' => $case['op'],
            'db' => $case['db'],
        ];
        if (array_key_exists('ip', $case)) {
            $entry['ip'] = $case['ip'];
        }
        if (array_key_exists('error_ip', $case)) {
            $entry['error_ip'] = $case['error_ip'];
        }
        if (array_key_exists('ok_ip', $case)) {
            $entry['ok_ip'] = $case['ok_ip'];
        }
        if (array_key_exists('bytes_fields', $case)) {
            $entry['bytes_fields'] = $case['bytes_fields'];
        }
        $entry['expected'] = $expected;
        if (array_key_exists('notes', $case)) {
            $entry['notes'] = $case['notes'];
        }
        $outCases[] = $entry;
    }

    $fixtureName = basename($caseFile);
    $fixtureData = [
        'generated_by' => $generatedBy,
        'group' => $group,
        'cases' => $outCases,
    ];
    $json = json_encode($fixtureData, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
    file_put_contents($fixturesDir . '/' . $fixtureName, $json . "\n");

    $manifestFiles[$fixtureName] = count($outCases);
    $totalCases += count($outCases);
}

ksort($manifestFiles, SORT_STRING);
$manifest = [
    'format_version' => 1,
    'generated_by' => $generatedBy,
    'dbs' => $generatedDbs,
    'files' => $manifestFiles,
    'total_cases' => $totalCases,
];
$manifestJson = json_encode($manifest, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
file_put_contents($fixturesDir . '/manifest.json', $manifestJson . "\n");

fwrite(STDOUT, "Generated {$totalCases} fixtures across " . count($manifestFiles) . " groups and " . count($generatedDbs) . " synthetic .mmdb files.\n");
