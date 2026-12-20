<?php

declare(strict_types=1);

/**
 * Original synthetic MaxMind DB (v2.0) writer authored exclusively from the public
 * MaxMind DB File Format Specification v2.0 (https://maxmind.github.io/MaxMind-DB/).
 *
 * Uses ONLY RFC 5737 / RFC 3849 documentation IP ranges (192.0.2.0/24, 198.51.100.0/24,
 * 203.0.113.0/24, 2001:db8::/32) and invented place names and values.
 */

final class MmdbEncoder
{
    public const METADATA_MARKER = "\xAB\xCD\xEFMaxMind.com";
    public const SEPARATOR = "\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

    public const TYPE_POINTER = 1;
    public const TYPE_UTF8_STRING = 2;
    public const TYPE_DOUBLE = 3;
    public const TYPE_BYTES = 4;
    public const TYPE_UINT16 = 5;
    public const TYPE_UINT32 = 6;
    public const TYPE_MAP = 7;
    public const TYPE_INT32 = 8;
    public const TYPE_UINT64 = 9;
    public const TYPE_UINT128 = 10;
    public const TYPE_ARRAY = 11;
    public const TYPE_CONTAINER_DEPRECATED = 12;
    public const TYPE_END_MARKER_DEPRECATED = 13;
    public const TYPE_BOOLEAN = 14;
    public const TYPE_FLOAT = 15;

    public static function ctrlHeader(int $type, int $size): string
    {
        if ($size < 0 || $size > 16843036) {
            throw new InvalidArgumentException("Size out of MMDB range: {$size}");
        }
        $extraSize = '';
        if ($size < 29) {
            $sizeBits = $size;
        } elseif ($size < 285) {
            $sizeBits = 29;
            $extraSize = chr($size - 29);
        } elseif ($size < 65821) {
            $sizeBits = 30;
            $extraSize = pack('n', $size - 285);
        } else {
            $sizeBits = 31;
            $extraSize = substr(pack('N', $size - 65821), 1, 3);
        }

        if ($type < 8) {
            return chr(($type << 5) | $sizeBits) . $extraSize;
        }

        return chr($sizeBits) . chr($type - 7) . $extraSize;
    }

    public static function encodePointer(int $offset, ?int $forceSizeClass = null): string
    {
        if ($forceSizeClass === 0 || ($forceSizeClass === null && $offset < 2048)) {
            if ($offset < 0 || $offset >= 2048) {
                throw new InvalidArgumentException("SS=0 pointer out of range: {$offset}");
            }
            return chr(0x20 | (($offset >> 8) & 0x07)) . chr($offset & 0xFF);
        }
        if ($forceSizeClass === 1 || ($forceSizeClass === null && $offset < 526336)) {
            $v = $offset - 2048;
            if ($v < 0 || $v >= (1 << 19)) {
                throw new InvalidArgumentException("SS=1 pointer out of range: {$offset}");
            }
            return chr(0x28 | (($v >> 16) & 0x07)) . pack('n', $v & 0xFFFF);
        }
        if ($forceSizeClass === 2 || ($forceSizeClass === null && $offset < 134744064)) {
            $v = $offset - 526336;
            if ($v < 0 || $v >= (1 << 27)) {
                throw new InvalidArgumentException("SS=2 pointer out of range: {$offset}");
            }
            return chr(0x30 | (($v >> 24) & 0x07)) . substr(pack('N', $v), 1, 3);
        }
        if ($offset < 0 || $offset > 0xFFFFFFFF) {
            throw new InvalidArgumentException("SS=3 pointer out of range: {$offset}");
        }
        return chr(0x38) . pack('N', $offset);
    }

    public static function encodeString(string $s): string
    {
        return self::ctrlHeader(self::TYPE_UTF8_STRING, strlen($s)) . $s;
    }

    public static function encodeBytes(string $b): string
    {
        return self::ctrlHeader(self::TYPE_BYTES, strlen($b)) . $b;
    }

    public static function encodeDouble(float $v): string
    {
        return self::ctrlHeader(self::TYPE_DOUBLE, 8) . pack('E', $v);
    }

    public static function encodeFloat(float $v): string
    {
        return self::ctrlHeader(self::TYPE_FLOAT, 4) . pack('G', $v);
    }

    public static function encodeBool(bool $v): string
    {
        return self::ctrlHeader(self::TYPE_BOOLEAN, $v ? 1 : 0);
    }

    public static function encodeUint16(int $v): string
    {
        if ($v < 0 || $v > 0xFFFF) {
            throw new InvalidArgumentException("uint16 out of range: {$v}");
        }
        $bytes = self::minimalUintBytes((string) $v);
        return self::ctrlHeader(self::TYPE_UINT16, strlen($bytes)) . $bytes;
    }

    public static function encodeUint32(int $v): string
    {
        if ($v < 0 || $v > 0xFFFFFFFF) {
            throw new InvalidArgumentException("uint32 out of range: {$v}");
        }
        $bytes = self::minimalUintBytes((string) $v);
        return self::ctrlHeader(self::TYPE_UINT32, strlen($bytes)) . $bytes;
    }

    public static function encodeInt32(int $v): string
    {
        if ($v < -2147483648 || $v > 2147483647) {
            throw new InvalidArgumentException("int32 out of range: {$v}");
        }
        if ($v === 0) {
            return self::ctrlHeader(self::TYPE_INT32, 0);
        }
        if ($v > 0) {
            $bytes = self::minimalUintBytes((string) $v);
            return self::ctrlHeader(self::TYPE_INT32, strlen($bytes)) . $bytes;
        }
        // Negative int32 MUST be 4 bytes in two's complement big-endian.
        $bytes = pack('N', $v & 0xFFFFFFFF);
        return self::ctrlHeader(self::TYPE_INT32, 4) . $bytes;
    }

    public static function encodeUint64(int|string $v): string
    {
        $bytes = self::minimalUintBytes((string) $v);
        if (strlen($bytes) > 8) {
            throw new InvalidArgumentException("uint64 out of range: {$v}");
        }
        return self::ctrlHeader(self::TYPE_UINT64, strlen($bytes)) . $bytes;
    }

    public static function encodeUint128(int|string $v): string
    {
        $bytes = self::minimalUintBytes((string) $v);
        if (strlen($bytes) > 16) {
            throw new InvalidArgumentException("uint128 out of range: {$v}");
        }
        return self::ctrlHeader(self::TYPE_UINT128, strlen($bytes)) . $bytes;
    }

    /**
     * @param list<string> $encodedItems
     */
    public static function encodeArrayRaw(array $encodedItems): string
    {
        return self::ctrlHeader(self::TYPE_ARRAY, count($encodedItems)) . implode('', $encodedItems);
    }

    /**
     * @param list<array{0:string, 1:string}> $encodedPairs
     */
    public static function encodeMapRaw(array $encodedPairs): string
    {
        $out = self::ctrlHeader(self::TYPE_MAP, count($encodedPairs));
        foreach ($encodedPairs as [$k, $v]) {
            $out .= $k . $v;
        }
        return $out;
    }

    /**
     * Encode a typed descriptor tree into MMDB binary bytes.
     *
     * Supported descriptors:
     *   ['t' => 'str', 'v' => string]
     *   ['t' => 'bytes', 'v' => string]
     *   ['t' => 'double', 'v' => float]
     *   ['t' => 'float', 'v' => float]
     *   ['t' => 'bool', 'v' => bool]
     *   ['t' => 'u16', 'v' => int]
     *   ['t' => 'u32', 'v' => int]
     *   ['t' => 'i32', 'v' => int]
     *   ['t' => 'u64', 'v' => int|string]
     *   ['t' => 'u128', 'v' => int|string]
     *   ['t' => 'array', 'v' => list<descriptor>]
     *   ['t' => 'map', 'v' => array<string, descriptor>]
     *   ['t' => 'raw', 'v' => string]
     */
    public static function encodeTyped(array $desc): string
    {
        return match ($desc['t']) {
            'str' => self::encodeString($desc['v']),
            'bytes' => self::encodeBytes($desc['v']),
            'double' => self::encodeDouble($desc['v']),
            'float' => self::encodeFloat($desc['v']),
            'bool' => self::encodeBool($desc['v']),
            'u16' => self::encodeUint16($desc['v']),
            'u32' => self::encodeUint32($desc['v']),
            'i32' => self::encodeInt32($desc['v']),
            'u64' => self::encodeUint64($desc['v']),
            'u128' => self::encodeUint128($desc['v']),
            'array' => self::encodeArrayRaw(array_map([self::class, 'encodeTyped'], $desc['v'])),
            'map' => self::encodeMapRaw(
                array_map(
                    static fn (string $k, array $v): array => [self::encodeString($k), self::encodeTyped($v)],
                    array_keys($desc['v']),
                    array_values($desc['v'])
                )
            ),
            'raw' => $desc['v'],
            default => throw new InvalidArgumentException("Unknown descriptor type: {$desc['t']}"),
        };
    }

    private static function minimalUintBytes(string $decimal): string
    {
        $n = gmp_init($decimal, 10);
        if (gmp_cmp($n, 0) < 0) {
            throw new InvalidArgumentException("Negative unsigned int: {$decimal}");
        }
        if (gmp_cmp($n, 0) === 0) {
            return '';
        }
        return gmp_export($n, 1, GMP_MSW_FIRST | GMP_BIG_ENDIAN);
    }
}

/**
 * Simple deterministic MaxMind DB binary search tree builder.
 */
final class MmdbTreeBuilder
{
    private const KIND_NODE = 0;
    private const KIND_EMPTY = 1;
    private const KIND_DATA = 2;
    private const KIND_RAW_RECORD = 3;

    /** @var list<array{0: array{0:int,1:int}, 1: array{0:int,1:int}}> */
    private array $nodes = [];
    private int $ipVersion;
    private int $recordSize;
    private string $dataSection = '';

    public function __construct(int $ipVersion, int $recordSize, bool $emptyTree = false)
    {
        $this->ipVersion = $ipVersion;
        $this->recordSize = $recordSize;
        if (!$emptyTree) {
            $this->nodes[] = [[self::KIND_EMPTY, 0], [self::KIND_EMPTY, 0]];
        }
    }

    public function appendData(string $encoded): int
    {
        $offset = strlen($this->dataSection);
        $this->dataSection .= $encoded;
        return $offset;
    }

    public function appendTyped(array $desc): int
    {
        return $this->appendData(MmdbEncoder::encodeTyped($desc));
    }

    public function dataSectionLength(): int
    {
        return strlen($this->dataSection);
    }

    public function insertCidrData(string $cidr, int $dataOffset): void
    {
        $this->insertCidrTarget($cidr, [self::KIND_DATA, $dataOffset]);
    }

    public function insertCidrRawRecord(string $cidr, int $rawRecord): void
    {
        $this->insertCidrTarget($cidr, [self::KIND_RAW_RECORD, $rawRecord]);
    }

    public function ensurePrefixNode(string $cidr): int
    {
        [$bits, $prefixLen] = $this->parseCidr($cidr);
        $node = 0;
        for ($i = 0; $i < $prefixLen; ++$i) {
            $bit = $bits[$i];
            $entry = $this->nodes[$node][$bit];
            if ($entry[0] !== self::KIND_NODE) {
                $childIdx = count($this->nodes);
                $this->nodes[] = [$entry, $entry];
                $this->nodes[$node][$bit] = [self::KIND_NODE, $childIdx];
                $node = $childIdx;
            } else {
                $node = $entry[1];
            }
        }
        return $node;
    }

    public function insertCidrAlias(string $cidr, int $targetNode): void
    {
        $this->insertCidrTarget($cidr, [self::KIND_NODE, $targetNode]);
    }

    /**
     * @param array{0:int, 1:int} $target
     */
    private function insertCidrTarget(string $cidr, array $target): void
    {
        [$bits, $prefixLen] = $this->parseCidr($cidr);
        if ($prefixLen === 0) {
            $this->nodes[0] = [$target, $target];
            return;
        }
        $node = 0;
        for ($i = 0; $i < $prefixLen - 1; ++$i) {
            $bit = $bits[$i];
            $entry = $this->nodes[$node][$bit];
            if ($entry[0] !== self::KIND_NODE) {
                $childIdx = count($this->nodes);
                $this->nodes[] = [$entry, $entry];
                $this->nodes[$node][$bit] = [self::KIND_NODE, $childIdx];
                $node = $childIdx;
            } else {
                $node = $entry[1];
            }
        }
        $this->nodes[$node][$bits[$prefixLen - 1]] = $target;
    }

    /**
     * @return array{0: list<int>, 1: int}
     */
    private function parseCidr(string $cidr): array
    {
        [$ip, $prefixStr] = explode('/', $cidr, 2);
        $prefixLen = (int) $prefixStr;
        $packed = inet_pton($ip);
        if ($packed === false) {
            throw new InvalidArgumentException("Invalid IP in CIDR: {$cidr}");
        }
        $bytes = array_values(unpack('C*', $packed));
        if ($this->ipVersion === 6 && count($bytes) === 4) {
            // IPv4 address placed in ::/96 of an IPv6 tree.
            $bytes = array_merge(array_fill(0, 12, 0), $bytes);
            $prefixLen += 96;
        } elseif ($this->ipVersion === 4 && count($bytes) !== 4) {
            throw new InvalidArgumentException("IPv6 CIDR in IPv4 tree: {$cidr}");
        }
        $bits = [];
        foreach ($bytes as $b) {
            for ($s = 7; $s >= 0; --$s) {
                $bits[] = ($b >> $s) & 1;
            }
        }
        return [$bits, $prefixLen];
    }

    public function nodeCount(): int
    {
        return count($this->nodes);
    }

    public function buildSearchTree(): string
    {
        $nodeCount = count($this->nodes);
        $tree = '';
        foreach ($this->nodes as [$leftEntry, $rightEntry]) {
            $left = $this->resolveEntry($leftEntry, $nodeCount);
            $right = $this->resolveEntry($rightEntry, $nodeCount);
            $tree .= self::packNode($left, $right, $this->recordSize);
        }
        return $tree;
    }

    /**
     * @param array{0:int, 1:int} $entry
     */
    private function resolveEntry(array $entry, int $nodeCount): int
    {
        return match ($entry[0]) {
            self::KIND_NODE => $entry[1],
            self::KIND_EMPTY => $nodeCount,
            self::KIND_DATA => $nodeCount + 16 + $entry[1],
            self::KIND_RAW_RECORD => $entry[1],
            default => throw new LogicException("Invalid node entry kind"),
        };
    }

    public static function packNode(int $left, int $right, int $recordSize): string
    {
        return match ($recordSize) {
            24 => substr(pack('N', $left), 1, 3) . substr(pack('N', $right), 1, 3),
            28 => substr(pack('N', $left), 1, 3)
                . chr((($left >> 20) & 0xF0) | (($right >> 24) & 0x0F))
                . substr(pack('N', $right), 1, 3),
            32 => pack('NN', $left, $right),
            default => throw new InvalidArgumentException("Unsupported record size: {$recordSize}"),
        };
    }

    public function buildDatabase(array $metadataOverrides = [], ?string $rawMetadata = null): string
    {
        $tree = $this->buildSearchTree();
        if ($rawMetadata === null) {
            $meta = array_merge([
                'binary_format_major_version' => ['t' => 'u16', 'v' => 2],
                'binary_format_minor_version' => ['t' => 'u16', 'v' => 0],
                'build_epoch' => ['t' => 'u64', 'v' => 1765843200],
                'database_type' => ['t' => 'str', 'v' => 'Synthetic-Test'],
                'description' => [
                    't' => 'map',
                    'v' => [
                        'en' => ['t' => 'str', 'v' => 'Synthetic MMDB test database'],
                    ],
                ],
                'ip_version' => ['t' => 'u16', 'v' => $this->ipVersion],
                'languages' => [
                    't' => 'array',
                    'v' => [['t' => 'str', 'v' => 'en']],
                ],
                'node_count' => ['t' => 'u32', 'v' => count($this->nodes)],
                'record_size' => ['t' => 'u16', 'v' => $this->recordSize],
            ], $metadataOverrides);
            foreach ($meta as $k => $v) {
                if ($v === null) {
                    unset($meta[$k]);
                }
            }
            $rawMetadata = MmdbEncoder::encodeTyped(['t' => 'map', 'v' => $meta]);
        }

        return $tree . MmdbEncoder::SEPARATOR . $this->dataSection . MmdbEncoder::METADATA_MARKER . $rawMetadata;
    }
}

/**
 * Generates all deterministic synthetic .mmdb files into $outputDir.
 *
 * @return list<string> sorted basenames of generated database files
 */
function buildAllSyntheticMmdbs(string $outputDir): array
{
    if (!is_dir($outputDir) && !mkdir($outputDir, 0775, true) && !is_dir($outputDir)) {
        throw new RuntimeException("Could not create {$outputDir}");
    }

    $files = [];
    $write = static function (string $name, string $bytes) use ($outputDir, &$files): void {
        file_put_contents($outputDir . '/' . $name, $bytes);
        $files[] = $name;
    };

    // 1. IPv4 databases across all three record sizes (24, 28, 32).
    foreach ([24, 28, 32] as $recordSize) {
        $b = new MmdbTreeBuilder(4, $recordSize);
        $recAurelia = $b->appendTyped([
            't' => 'map',
            'v' => [
                'city' => [
                    't' => 'map',
                    'v' => [
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Aurelia'],
                                'nl' => ['t' => 'str', 'v' => 'Aurelië'],
                            ],
                        ],
                    ],
                ],
                'country' => [
                    't' => 'map',
                    'v' => [
                        'iso_code' => ['t' => 'str', 'v' => 'XA'],
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Exampleland'],
                                'nl' => ['t' => 'str', 'v' => 'Voorbeeldland'],
                            ],
                        ],
                    ],
                ],
                'location' => [
                    't' => 'map',
                    'v' => [
                        'latitude' => ['t' => 'double', 'v' => 52.3702],
                        'longitude' => ['t' => 'double', 'v' => 4.8952],
                        'metro_code' => ['t' => 'u16', 'v' => 701],
                        'time_zone' => ['t' => 'str', 'v' => 'Etc/UTC'],
                    ],
                ],
                'network_label' => ['t' => 'str', 'v' => '192.0.2.0/24'],
            ],
        ]);
        $recAureliaEast = $b->appendTyped([
            't' => 'map',
            'v' => [
                'city' => [
                    't' => 'map',
                    'v' => [
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Aurelia East'],
                                'nl' => ['t' => 'str', 'v' => 'Aurelië Oost'],
                            ],
                        ],
                    ],
                ],
                'country' => [
                    't' => 'map',
                    'v' => [
                        'iso_code' => ['t' => 'str', 'v' => 'XA'],
                    ],
                ],
                'network_label' => ['t' => 'str', 'v' => '192.0.2.128/25'],
            ],
        ]);
        $recAureliaHarbor = $b->appendTyped([
            't' => 'map',
            'v' => [
                'city' => [
                    't' => 'map',
                    'v' => [
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Aurelia Harbor'],
                            ],
                        ],
                    ],
                ],
                'country' => [
                    't' => 'map',
                    'v' => [
                        'iso_code' => ['t' => 'str', 'v' => 'XA'],
                    ],
                ],
                'network_label' => ['t' => 'str', 'v' => '192.0.2.129/32'],
            ],
        ]);
        $recBorealis = $b->appendTyped([
            't' => 'map',
            'v' => [
                'city' => [
                    't' => 'map',
                    'v' => [
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Borealis'],
                            ],
                        ],
                    ],
                ],
                'country' => [
                    't' => 'map',
                    'v' => [
                        'iso_code' => ['t' => 'str', 'v' => 'XB'],
                    ],
                ],
                'network_label' => ['t' => 'str', 'v' => '198.51.100.0/28'],
            ],
        ]);
        $recCaledon = $b->appendTyped([
            't' => 'map',
            'v' => [
                'city' => [
                    't' => 'map',
                    'v' => [
                        'names' => [
                            't' => 'map',
                            'v' => [
                                'en' => ['t' => 'str', 'v' => 'Caledon'],
                            ],
                        ],
                    ],
                ],
                'country' => [
                    't' => 'map',
                    'v' => [
                        'iso_code' => ['t' => 'str', 'v' => 'XC'],
                    ],
                ],
                'network_label' => ['t' => 'str', 'v' => '203.0.113.64/26'],
            ],
        ]);

        $b->insertCidrData('192.0.2.0/24', $recAurelia);
        $b->insertCidrData('192.0.2.128/25', $recAureliaEast);
        $b->insertCidrData('192.0.2.129/32', $recAureliaHarbor);
        $b->insertCidrData('198.51.100.0/28', $recBorealis);
        $b->insertCidrData('203.0.113.64/26', $recCaledon);

        $write("synth_ipv4_{$recordSize}.mmdb", $b->buildDatabase([
            'database_type' => ['t' => 'str', 'v' => 'Synthetic-City'],
            'languages' => [
                't' => 'array',
                'v' => [['t' => 'str', 'v' => 'en'], ['t' => 'str', 'v' => 'nl']],
            ],
            'description' => [
                't' => 'map',
                'v' => [
                    'en' => ['t' => 'str', 'v' => "Synthetic IPv4 {$recordSize}-bit city database"],
                    'nl' => ['t' => 'str', 'v' => "Synthetische IPv4 {$recordSize}-bit stadsdatabase"],
                ],
            ],
        ]));
    }

    // 2. IPv6 databases across all three record sizes (24, 28, 32) with IPv4 subtree and aliases.
    foreach ([24, 28, 32] as $recordSize) {
        $b = new MmdbTreeBuilder(6, $recordSize);
        $recV4A = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v4-a'], 'label' => ['t' => 'str', 'v' => '192.0.2.0/24']]]);
        $recV4B = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v4-b'], 'label' => ['t' => 'str', 'v' => '198.51.100.16/28']]]);
        $recV4Host = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v4-host'], 'label' => ['t' => 'str', 'v' => '203.0.113.7/32']]]);
        $recV6Root = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v6-root'], 'label' => ['t' => 'str', 'v' => '2001:db8::/32']]]);
        $recV6North = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v6-north'], 'label' => ['t' => 'str', 'v' => '2001:db8:1::/48']]]);
        $recV6East = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v6-east'], 'label' => ['t' => 'str', 'v' => '2001:db8:1:2::/64']]]);
        $recV6Host = $b->appendTyped(['t' => 'map', 'v' => ['zone' => ['t' => 'str', 'v' => 'doc-v6-host'], 'label' => ['t' => 'str', 'v' => '2001:db8:1:2::42/128']]]);

        $b->insertCidrData('192.0.2.0/24', $recV4A);
        $b->insertCidrData('198.51.100.16/28', $recV4B);
        $b->insertCidrData('203.0.113.7/32', $recV4Host);

        $ipv4Root = $b->ensurePrefixNode('::/96');
        $b->insertCidrAlias('::ffff:0:0/96', $ipv4Root);
        $b->insertCidrAlias('2002::/16', $ipv4Root);

        $b->insertCidrData('2001:db8::/32', $recV6Root);
        $b->insertCidrData('2001:db8:1::/48', $recV6North);
        $b->insertCidrData('2001:db8:1:2::/64', $recV6East);
        $b->insertCidrData('2001:db8:1:2::42/128', $recV6Host);

        $write("synth_ipv6_{$recordSize}.mmdb", $b->buildDatabase([
            'database_type' => ['t' => 'str', 'v' => 'Synthetic-DualStack'],
            'description' => [
                't' => 'map',
                'v' => [
                    'en' => ['t' => 'str', 'v' => "Synthetic IPv6 {$recordSize}-bit database"],
                ],
            ],
        ]));
    }

    // 3. IPv6 database with no IPv4 search tree (::/64 covers all of ::/96).
    $b = new MmdbTreeBuilder(6, 24);
    $recZero64 = $b->appendTyped(['t' => 'str', 'v' => 'synthetic-zero-64']);
    $b->insertCidrData('::/64', $recZero64);
    $write('synth_no_ipv4_tree.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-NoIPv4Tree'],
    ]));

    // 4. Empty tree (node_count = 0), omitted optional languages & description, minor_version = 1.
    $b = new MmdbTreeBuilder(4, 24, true);
    $write('synth_empty_tree.mmdb', $b->buildDatabase([
        'binary_format_minor_version' => ['t' => 'u16', 'v' => 1],
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-Empty'],
        'languages' => null,
        'description' => null,
        'build_epoch' => ['t' => 'u64', 'v' => '9223372036854775808'], // 2^63 > signed i64 max
    ]));

    // 4b. Non-2 binary_format_major_version (major=3, minor=2) with a valid IPv4 record.
    $b = new MmdbTreeBuilder(4, 24);
    $recMajorV3 = $b->appendTyped([
        't' => 'map',
        'v' => ['label' => ['t' => 'str', 'v' => 'major-v3-ok']],
    ]);
    $b->insertCidrData('192.0.2.1/32', $recMajorV3);
    $write('synth_major_v3.mmdb', $b->buildDatabase([
        'binary_format_major_version' => ['t' => 'u16', 'v' => 3],
        'binary_format_minor_version' => ['t' => 'u16', 'v' => 2],
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-MajorV3'],
    ]));

    // 5. All data types, zeros, maxima, negative ints, special floats, extended sizes, root scalars.
    $b = new MmdbTreeBuilder(6, 24);
    $recAll = $b->appendTyped([
        't' => 'map',
        'v' => [
            'array' => [
                't' => 'array',
                'v' => [
                    ['t' => 'u32', 'v' => 1],
                    ['t' => 'str', 'v' => 'two'],
                    ['t' => 'bool', 'v' => true],
                    ['t' => 'array', 'v' => [['t' => 'u16', 'v' => 3], ['t' => 'u16', 'v' => 4]]],
                ],
            ],
            'bool_false' => ['t' => 'bool', 'v' => false],
            'bool_true' => ['t' => 'bool', 'v' => true],
            'bytes' => ['t' => 'bytes', 'v' => "\x00\x01\x7F\x80\xFE\xFF"],
            'double' => ['t' => 'double', 'v' => -12345.6789012345],
            'float_approx' => ['t' => 'float', 'v' => 1.1],
            'float_exact' => ['t' => 'float', 'v' => 3.25],
            'int32_max' => ['t' => 'i32', 'v' => 2147483647],
            'int32_min' => ['t' => 'i32', 'v' => -2147483648],
            'int32_neg' => ['t' => 'i32', 'v' => -268435456],
            'int32_pos_1b' => ['t' => 'i32', 'v' => 255],
            'int32_pos_3b' => ['t' => 'i32', 'v' => 16777215],
            'map' => [
                't' => 'map',
                'v' => [
                    'nested' => [
                        't' => 'map',
                        'v' => [
                            'flag' => ['t' => 'bool', 'v' => true],
                            'items' => [
                                't' => 'array',
                                'v' => [['t' => 'str', 'v' => 'alpha'], ['t' => 'str', 'v' => 'beta']],
                            ],
                        ],
                    ],
                ],
            ],
            'uint128_big' => ['t' => 'u128', 'v' => '1329227995784915872903807060280344576'],
            'uint128_max' => ['t' => 'u128', 'v' => '340282366920938463463374607431768211455'],
            'uint128_small' => ['t' => 'u128', 'v' => 42],
            'uint16_1b' => ['t' => 'u16', 'v' => 200],
            'uint16_max' => ['t' => 'u16', 'v' => 65535],
            'uint32_max' => ['t' => 'u32', 'v' => 4294967295],
            'uint32_mid' => ['t' => 'u32', 'v' => 305419896],
            'uint64_high_bit' => ['t' => 'u64', 'v' => '9223372036854775808'],
            'uint64_max' => ['t' => 'u64', 'v' => '18446744073709551615'],
            'uint64_mid' => ['t' => 'u64', 'v' => '1152921504606846976'],
            'utf8_string' => ['t' => 'str', 'v' => 'Synthetic café — 日本語 ★'],
        ],
    ]);
    $recZeros = $b->appendTyped([
        't' => 'map',
        'v' => [
            'array' => ['t' => 'array', 'v' => []],
            'boolean' => ['t' => 'bool', 'v' => false],
            'bytes' => ['t' => 'bytes', 'v' => ''],
            'double' => ['t' => 'double', 'v' => 0.0],
            'float' => ['t' => 'float', 'v' => 0.0],
            'int32' => ['t' => 'i32', 'v' => 0],
            'map' => ['t' => 'map', 'v' => []],
            'uint128' => ['t' => 'u128', 'v' => 0],
            'uint16' => ['t' => 'u16', 'v' => 0],
            'uint32' => ['t' => 'u32', 'v' => 0],
            'uint64' => ['t' => 'u64', 'v' => 0],
            'utf8_string' => ['t' => 'str', 'v' => ''],
        ],
    ]);
    $recSpecialFloats = $b->appendTyped([
        't' => 'map',
        'v' => [
            'double_inf' => ['t' => 'double', 'v' => INF],
            'double_neg_inf' => ['t' => 'double', 'v' => -INF],
            'float_inf' => ['t' => 'float', 'v' => INF],
            'float_neg_inf' => ['t' => 'float', 'v' => -INF],
        ],
    ]);
    $extArr = [];
    for ($i = 0; $i < 32; ++$i) {
        $extArr[] = ['t' => 'u16', 'v' => $i];
    }
    $extMap = [];
    for ($i = 0; $i < 30; ++$i) {
        $extMap[sprintf('k%02d', $i)] = ['t' => 'u16', 'v' => $i];
    }
    $recExtSizes = $b->appendTyped([
        't' => 'map',
        'v' => [
            'arr_32' => ['t' => 'array', 'v' => $extArr],
            'bytes_300' => ['t' => 'bytes', 'v' => str_repeat("\x5A", 300)],
            'map_30' => ['t' => 'map', 'v' => $extMap],
            'str_28' => ['t' => 'str', 'v' => str_repeat('a', 28)],
            'str_284' => ['t' => 'str', 'v' => str_repeat('c', 284)],
            'str_285' => ['t' => 'str', 'v' => str_repeat('d', 285)],
            'str_29' => ['t' => 'str', 'v' => str_repeat('b', 29)],
            'str_65821' => ['t' => 'str', 'v' => str_repeat('e', 65821)],
        ],
    ]);
    $recRootStr = $b->appendTyped(['t' => 'str', 'v' => 'top-level-string']);
    $recRootArr = $b->appendTyped(['t' => 'array', 'v' => [['t' => 'u16', 'v' => 10], ['t' => 'u16', 'v' => 20]]]);
    $recRootInt = $b->appendTyped(['t' => 'u32', 'v' => 99]);

    $b->insertCidrData('192.0.2.1/32', $recAll);
    $b->insertCidrData('192.0.2.2/32', $recZeros);
    $b->insertCidrData('192.0.2.3/32', $recSpecialFloats);
    $b->insertCidrData('192.0.2.4/32', $recExtSizes);
    $b->insertCidrData('192.0.2.5/32', $recRootStr);
    $b->insertCidrData('192.0.2.6/32', $recRootArr);
    $b->insertCidrData('192.0.2.7/32', $recRootInt);
    $write('synth_all_types.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-AllTypes'],
    ]));

    // 6. Pointers: SS=0, SS=1, SS=3, map key pointers, value pointers, metadata pointers, and decoy marker.
    $b = new MmdbTreeBuilder(4, 24);
    $offSharedKey = $b->appendData(MmdbEncoder::encodeString('shared_region'));
    $offSharedVal = $b->appendData(MmdbEncoder::encodeString('Northwind'));
    $offDecoy = $b->appendData(MmdbEncoder::encodeBytes('decoy ' . MmdbEncoder::METADATA_MARKER . ' inside data'));
    // Record using SS=0 pointers for key and value, plus decoy string.
    $recPtr0 = $b->appendData(MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodePointer($offSharedKey, 0), MmdbEncoder::encodePointer($offSharedVal, 0)],
        [MmdbEncoder::encodeString('decoy'), MmdbEncoder::encodePointer($offDecoy, 0)],
    ]));
    // Record using SS=3 (32-bit) pointers back to offset 0 / shared val.
    $recPtr3 = $b->appendData(MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodePointer($offSharedKey, 3), MmdbEncoder::encodePointer($offSharedVal, 3)],
    ]));
    // Pad data section past offset 2048 so we can exercise SS=1 (19-bit + 2048).
    $padNeeded = max(0, 2060 - $b->dataSectionLength());
    if ($padNeeded > 0) {
        $b->appendData(MmdbEncoder::encodeBytes(str_repeat("\x00", $padNeeded)));
    }
    $offFarVal = $b->appendData(MmdbEncoder::encodeString('Silverton-Far-SS1'));
    $recPtr1 = $b->appendData(MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodeString('place'), MmdbEncoder::encodePointer($offFarVal, 1)],
        [MmdbEncoder::encodePointer($offSharedKey, 0), MmdbEncoder::encodePointer($offSharedVal, 0)],
    ]));
    // Build metadata with internal metadata-relative pointers.
    // Metadata map layout: first encode values referenced by pointers, wait - root must be at offset 0 of metadata!
    // Put a map at offset 0 whose first key/value appear inline and later keys/values point back to earlier ones.
    $metaMapHeader = MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_MAP, 9);
    $metaBuf = $metaMapHeader;
    $offMetaEn = strlen($metaBuf);
    // Let's place 'languages' first so 'en' is defined inline, then reuse 'en' via pointer in 'description'!
    $metaBuf .= MmdbEncoder::encodeString('languages');
    $metaBuf .= MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1);
    $offMetaEn = strlen($metaBuf);
    $metaBuf .= MmdbEncoder::encodeString('en');
    // Now 'database_type' inline, and reuse it via pointer in description['en']!
    $metaBuf .= MmdbEncoder::encodeString('database_type');
    $offMetaDbType = strlen($metaBuf);
    $metaBuf .= MmdbEncoder::encodeString('Synthetic-Pointers-Metadata');
    // 'description' map using pointers to $offMetaEn and $offMetaDbType (relative to metadata start!).
    $metaBuf .= MmdbEncoder::encodeString('description');
    $metaBuf .= MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodePointer($offMetaEn, 0), MmdbEncoder::encodePointer($offMetaDbType, 0)],
    ]);
    $metaBuf .= MmdbEncoder::encodeString('binary_format_major_version') . MmdbEncoder::encodeUint16(2);
    $metaBuf .= MmdbEncoder::encodeString('binary_format_minor_version') . MmdbEncoder::encodeUint16(0);
    $metaBuf .= MmdbEncoder::encodeString('build_epoch') . MmdbEncoder::encodeUint64(1765843200);
    $metaBuf .= MmdbEncoder::encodeString('ip_version') . MmdbEncoder::encodeUint16(4);
    $metaBuf .= MmdbEncoder::encodeString('record_size') . MmdbEncoder::encodeUint16(24);

    $b->insertCidrData('192.0.2.10/32', $recPtr0);
    $b->insertCidrData('192.0.2.11/32', $recPtr1);
    $b->insertCidrData('192.0.2.12/32', $recPtr3);
    $metaBuf .= MmdbEncoder::encodeString('node_count') . MmdbEncoder::encodeUint32($b->nodeCount());
    $write('synth_pointers.mmdb', $b->buildDatabase([], $metaBuf));

    // 6b. Pointer SS=2 (27-bit + 526336) in a dedicated small-compressing file.
    $b = new MmdbTreeBuilder(4, 24);
    // Add 526,340 bytes of unreferenced padding so target offset is >= 526,336.
    $b->appendData(str_repeat("\x00", 526340));
    $offSs2Target = $b->appendData(MmdbEncoder::encodeString('Veridia-Far-SS2'));
    $recPtr2 = $b->appendData(MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodeString('place'), MmdbEncoder::encodePointer($offSs2Target, 2)],
    ]));
    $b->insertCidrData('198.51.100.2/32', $recPtr2);
    $write('synth_pointer_ss2.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-PointerSS2'],
    ]));

    // 7. Exact resource-limit boundary database (all MUST succeed).
    $b = new MmdbTreeBuilder(4, 24);
    // 192.0.2.1: 512 nested 1-element arrays around uint16(0) -> depth 512.
    $bufDepth512 = MmdbEncoder::encodeUint16(0);
    for ($i = 0; $i < 512; ++$i) {
        $bufDepth512 = MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1) . $bufDepth512;
    }
    $offDepth512 = $b->appendData($bufDepth512);

    // 192.0.2.2: 256 arrays joined via 256 pointers -> depth 512.
    $prev = $b->appendData(MmdbEncoder::encodeUint16(7));
    for ($i = 0; $i < 256; ++$i) {
        $prev = $b->appendData(
            MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1) . MmdbEncoder::encodePointer($prev)
        );
    }
    $offPtrDepth512 = $prev;

    // 192.0.2.3: 65,535-element array of uint16(0) -> 65,536 values including root.
    $offValLimitOk = $b->appendData(
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 65535) . str_repeat(MmdbEncoder::encodeUint16(0), 65535)
    );

    // 192.0.2.4: exact 2 MiB (2,097,152 bytes) payload via 32 pointers to 65,535-byte string + 32-byte string.
    $offChunk65535 = $b->appendData(MmdbEncoder::encodeString(str_repeat('z', 65535)));
    $items = [];
    for ($i = 0; $i < 32; ++$i) {
        $items[] = MmdbEncoder::encodePointer($offChunk65535);
    }
    $items[] = MmdbEncoder::encodeString(str_repeat('z', 32));
    $offPayloadLimitOk = $b->appendData(MmdbEncoder::encodeArrayRaw($items));

    $b->insertCidrData('192.0.2.1/32', $offDepth512);
    $b->insertCidrData('192.0.2.2/32', $offPtrDepth512);
    $b->insertCidrData('192.0.2.3/32', $offValLimitOk);
    $b->insertCidrData('192.0.2.4/32', $offPayloadLimitOk);
    // Over-limit entries in the same DB to verify budgets reset after a failed lookup.
    $offValOver = $b->appendData(MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 65536));
    $offPayOver = $b->appendData(MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 2097153));
    $b->insertCidrData('192.0.2.10/32', $offValOver);
    $b->insertCidrData('192.0.2.11/32', $offPayOver);
    $write('synth_limits_ok.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-LimitsOk'],
    ]));

    // 8. Deliberately broken / adversarial databases.
    $write('broken_no_marker.mmdb', "This is not a MaxMind DB file.\n");

    $b = new MmdbTreeBuilder(4, 24);
    $write('broken_marker_too_far.mmdb', $b->buildDatabase() . str_repeat("\x00", 131073));

    $write('broken_metadata_not_map.mmdb', MmdbEncoder::METADATA_MARKER . MmdbEncoder::encodeUint16(1));

    $b = new MmdbTreeBuilder(4, 24);
    $write('broken_metadata_bad_record_size.mmdb', $b->buildDatabase([
        'record_size' => ['t' => 'u16', 'v' => 16],
    ]));

    $b = new MmdbTreeBuilder(4, 24);
    $write('broken_metadata_bad_ip_version.mmdb', $b->buildDatabase([
        'ip_version' => ['t' => 'u16', 'v' => 5],
    ]));

    $b = new MmdbTreeBuilder(4, 24);
    $write('broken_metadata_missing_node_count.mmdb', $b->buildDatabase([
        'node_count' => null,
    ]));

    $b = new MmdbTreeBuilder(4, 24);
    $write('broken_metadata_bad_languages.mmdb', $b->buildDatabase([
        'languages' => ['t' => 'array', 'v' => [['t' => 'u16', 'v' => 1]]],
    ]));

    // Metadata exceeding 2 MiB payload via pointers inside metadata.
    $b = new MmdbTreeBuilder(4, 24);
    $m = MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_MAP, 9);
    $m .= MmdbEncoder::encodeString('database_type');
    $offBigMetaStr = strlen($m);
    $m .= MmdbEncoder::encodeString(str_repeat('m', 65535));
    $m .= MmdbEncoder::encodeString('languages');
    $m .= MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 33);
    for ($i = 0; $i < 33; ++$i) {
        $m .= MmdbEncoder::encodePointer($offBigMetaStr);
    }
    $m .= MmdbEncoder::encodeString('binary_format_major_version') . MmdbEncoder::encodeUint16(2);
    $m .= MmdbEncoder::encodeString('binary_format_minor_version') . MmdbEncoder::encodeUint16(0);
    $m .= MmdbEncoder::encodeString('build_epoch') . MmdbEncoder::encodeUint64(1765843200);
    $m .= MmdbEncoder::encodeString('description') . MmdbEncoder::encodeMapRaw([]);
    $m .= MmdbEncoder::encodeString('ip_version') . MmdbEncoder::encodeUint16(4);
    $m .= MmdbEncoder::encodeString('node_count') . MmdbEncoder::encodeUint32($b->nodeCount());
    $m .= MmdbEncoder::encodeString('record_size') . MmdbEncoder::encodeUint16(24);
    $write('broken_metadata_payload_limit.mmdb', $b->buildDatabase([], $m));

    // Search tree cycle (node 0 left & right both point to node 0).
    $b = new MmdbTreeBuilder(4, 24);
    $b->insertCidrRawRecord('0.0.0.0/0', 0);
    $write('broken_tree_cycle.mmdb', $b->buildDatabase());

    // Search tree record landing in separator range (node_count + 5).
    $b = new MmdbTreeBuilder(4, 24);
    $b->insertCidrRawRecord('192.0.2.1/32', 0); // placeholder to finalize node_count
    $nc = $b->nodeCount();
    $b->insertCidrRawRecord('192.0.2.1/32', $nc + 5);
    $write('broken_tree_separator_ptr.mmdb', $b->buildDatabase());

    // Search tree record pointing past EOF.
    $b = new MmdbTreeBuilder(4, 24);
    $b->insertCidrRawRecord('192.0.2.1/32', 500000);
    $write('broken_tree_oob_ptr.mmdb', $b->buildDatabase());

    // Helper for single-record malformed data-section databases (IP 192.0.2.1/32).
    $makeBrokenData = static function (string $name, string $dataBytes, int $targetOffset = 0) use ($write): void {
        $b = new MmdbTreeBuilder(4, 24);
        $b->appendData($dataBytes);
        $b->insertCidrData('192.0.2.1/32', $targetOffset);
        $write($name, $b->buildDatabase([
            'database_type' => ['t' => 'str', 'v' => 'Synthetic-BrokenData'],
        ]));
    };

    $makeBrokenData('broken_data_oob_ptr.mmdb', MmdbEncoder::encodePointer(500000, 3));
    $makeBrokenData('broken_ptr_to_ptr.mmdb', MmdbEncoder::encodePointer(2, 0) . MmdbEncoder::encodePointer(4, 0) . MmdbEncoder::encodeUint16(1));
    $makeBrokenData('broken_self_ptr.mmdb', MmdbEncoder::encodePointer(0, 0));
    $makeBrokenData('broken_container_ptr_cycle.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1) . MmdbEncoder::encodePointer(0, 0));

    // Depth 513 (pointer-free arrays).
    $buf513 = MmdbEncoder::encodeUint16(0);
    for ($i = 0; $i < 513; ++$i) {
        $buf513 = MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1) . $buf513;
    }
    $makeBrokenData('broken_depth_513.mmdb', $buf513);

    // Depth 514 (257 arrays via 257 pointers).
    $bufChain = MmdbEncoder::encodeUint16(0);
    $prevOff = 0;
    for ($i = 0; $i < 257; ++$i) {
        $cur = strlen($bufChain);
        $bufChain .= MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 1) . MmdbEncoder::encodePointer($prevOff);
        $prevOff = $cur;
    }
    $makeBrokenData('broken_ptr_chain_depth_514.mmdb', $bufChain, $prevOff);

    // Pointer DAG fan-out DoS (depth 40, 2^40 logical leaves).
    $bufFan = MmdbEncoder::encodeUint16(0);
    $prevOff = 0;
    for ($i = 0; $i < 40; ++$i) {
        $cur = strlen($bufFan);
        $bufFan .= MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 2)
            . MmdbEncoder::encodePointer($prevOff, 0)
            . MmdbEncoder::encodePointer($prevOff, 0);
        $prevOff = $cur;
    }
    $makeBrokenData('broken_value_limit_fanout.mmdb', $bufFan, $prevOff);

    // Header-only oversized array (65,536 elements -> 65,537 values > 65,536).
    $makeBrokenData('broken_value_limit_over_array.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 65536));

    // Header-only oversized map (32,768 pairs -> 65,537 values > 65,536).
    $makeBrokenData('broken_value_limit_over_map.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_MAP, 32768));

    // Exactly 65,537 values, one more than the limit, with every element present.
    $makeBrokenData(
        'broken_value_limit_over_by_one.mmdb',
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_ARRAY, 65536) . str_repeat(MmdbEncoder::encodeUint16(1), 65536),
    );

    // A map at the value limit: 32,767 pairs are 65,534 values, 65,535 with the root.
    $mapPairs = [];
    for ($i = 0; $i < 32767; ++$i) {
        $mapPairs[] = [MmdbEncoder::encodeString(sprintf('k%05d', $i)), MmdbEncoder::encodeUint16(1)];
    }
    $b = new MmdbTreeBuilder(4, 24);
    $b->appendData(MmdbEncoder::encodeMapRaw($mapPairs));
    $b->insertCidrData('192.0.2.1/32', 0);
    $write('synth_map_value_limit_ok.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-MapLimit'],
    ]));

    // One pair more: 65,537 values with the root, every entry present.
    $mapPairs[] = [MmdbEncoder::encodeString('k32767'), MmdbEncoder::encodeUint16(1)];
    $makeBrokenData('broken_map_value_limit_over_by_one.mmdb', MmdbEncoder::encodeMapRaw($mapPairs));

    // Payload amplification > 2 MiB (UTF-8 string: 32 * 65535 + 33 = 2,097,153 bytes).
    $bufPayStr = MmdbEncoder::encodeString(str_repeat('s', 65535));
    $offPayArr = strlen($bufPayStr);
    $payItems = [];
    for ($i = 0; $i < 32; ++$i) {
        $payItems[] = MmdbEncoder::encodePointer(0, 0);
    }
    $payItems[] = MmdbEncoder::encodeString(str_repeat('s', 33));
    $bufPayStr .= MmdbEncoder::encodeArrayRaw($payItems);
    $makeBrokenData('broken_payload_limit_str.mmdb', $bufPayStr, $offPayArr);

    // Payload amplification > 2 MiB (bytes: 32 * 65535 + 33 = 2,097,153 bytes).
    $bufPayBytes = MmdbEncoder::encodeBytes(str_repeat("\x42", 65535));
    $offPayBytesArr = strlen($bufPayBytes);
    $payBytesItems = [];
    for ($i = 0; $i < 32; ++$i) {
        $payBytesItems[] = MmdbEncoder::encodePointer(0, 0);
    }
    $payBytesItems[] = MmdbEncoder::encodeBytes(str_repeat("\x42", 33));
    $bufPayBytes .= MmdbEncoder::encodeArrayRaw($payBytesItems);
    $makeBrokenData('broken_payload_limit_bytes.mmdb', $bufPayBytes, $offPayBytesArr);

    // Header-only oversized string (declaring 2,097,153 bytes with no payload).
    $makeBrokenData('broken_payload_header_over.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 2097153));

    // Bad widths and invalid/deprecated types.
    $makeBrokenData('broken_bad_double_size.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_DOUBLE, 4) . "\x00\x00\x00\x00");
    $makeBrokenData('broken_bad_float_size.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_FLOAT, 8) . str_repeat("\x00", 8));
    $makeBrokenData('broken_oversized_int32.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_INT32, 5) . "\x00\x00\x00\x00\x01");
    $makeBrokenData('broken_oversized_uint.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT32, 17));
    $makeBrokenData('broken_extended_type_zero.mmdb', "\x00\x00");
    $makeBrokenData('broken_deprecated_container_type.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_CONTAINER_DEPRECATED, 0));
    $makeBrokenData('broken_deprecated_end_marker_type.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_END_MARKER_DEPRECATED, 0));
    $makeBrokenData('broken_unknown_type.mmdb', MmdbEncoder::ctrlHeader(17, 0));
    $makeBrokenData(
        'broken_non_string_map_key.mmdb',
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_MAP, 1) . MmdbEncoder::encodeUint16(1) . MmdbEncoder::encodeString('val')
    );

    // Zero bytes after the metadata move its marker away from the end of the file: the marker starts
    // exactly 131,072 bytes before the end, the first byte of the window a reader searches, and then
    // one byte further back.
    $b = new MmdbTreeBuilder(4, 24);
    $edgeRecord = $b->appendTyped(['t' => 'str', 'v' => 'ok']);
    $b->insertCidrData('192.0.2.1/32', $edgeRecord);
    $plain = $b->buildDatabase(['database_type' => ['t' => 'str', 'v' => 'Synthetic-MarkerEdge']]);
    $markerFromEnd = strlen($plain) - strpos($plain, MmdbEncoder::METADATA_MARKER);
    $write('synth_marker_at_window_edge.mmdb', $plain . str_repeat("\x00", 131072 - $markerFromEnd));
    $write('broken_marker_one_byte_too_far.mmdb', $plain . str_repeat("\x00", 131072 - $markerFromEnd + 1));

    // Truncated string declaring 10,000 bytes when the file ends well before that.
    $b = new MmdbTreeBuilder(4, 24);
    $b->appendData(MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 10000) . 'short');
    $b->insertCidrData('192.0.2.1/32', 0);
    $write('broken_truncated_string.mmdb', $b->buildDatabase([
        'database_type' => ['t' => 'str', 'v' => 'Synthetic-Truncated'],
    ]));

    // int32 eight bytes wide: PHP rejects it too (only 0..=4 bytes decode).
    $makeBrokenData('broken_oversized_int32_8.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_INT32, 8) . "\x00\x00\x00\x00\x00\x00\x00\x05");

    // Empty file and a file holding only the metadata marker.
    $write('broken_empty_file.mmdb', '');
    $write('broken_marker_only.mmdb', MmdbEncoder::METADATA_MARKER);

    // 9. Deliberate differences from PHP: inputs PHP accepts, or reads across section bounds, that the
    //    ports reject. The fixtures record what PHP does; each port's tests assert its own behaviour
    //    instead of the fixture's value for these cases. One record, at 192.0.2.1/32.
    $makeDifference = static function (
        string $name,
        string $dataBytes,
        int $targetOffset = 0,
        array $metaOverrides = [],
        ?string $rawMeta = null,
    ) use ($write): void {
        $b = new MmdbTreeBuilder(4, 24);
        $b->appendData($dataBytes);
        $b->insertCidrData('192.0.2.1/32', $targetOffset);
        $write($name, $b->buildDatabase(array_merge([
            'database_type' => ['t' => 'str', 'v' => 'Synthetic-Difference'],
        ], $metaOverrides), $rawMeta));
    };

    // Metadata field types and ranges the format spec fixes and PHP does not check.
    $makeDifference('diff_meta_major_version_wide.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'binary_format_major_version' => ['t' => 'u32', 'v' => 70000],
    ]);
    $makeDifference('diff_meta_build_epoch_wide.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'build_epoch' => ['t' => 'u128', 'v' => '18446744073709551621'],
    ]);
    $makeDifference('diff_meta_node_count_wide.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'node_count' => ['t' => 'u64', 'v' => '4294967296'],
    ]);
    $makeDifference('diff_meta_node_count_too_large.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'node_count' => ['t' => 'u32', 'v' => 100],
    ]);
    $makeDifference('diff_meta_languages_map.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'languages' => ['t' => 'raw', 'v' => MmdbEncoder::encodeMapRaw([
            [MmdbEncoder::encodeString('en'), MmdbEncoder::encodeString('x')],
        ])],
    ]);
    $makeDifference('diff_meta_description_array.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'description' => ['t' => 'array', 'v' => [
            ['t' => 'str', 'v' => 'a'],
            ['t' => 'str', 'v' => 'b'],
        ]],
    ]);
    $makeDifference('diff_meta_database_type_bytes.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'database_type' => ['t' => 'bytes', 'v' => 'Synthetic-Difference'],
    ]);
    $makeDifference('diff_meta_database_type_invalid_utf8.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'database_type' => ['t' => 'raw', 'v' => MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 2) . "\xFF\xFE"],
    ]);
    $makeDifference('diff_meta_description_bytes_value.mmdb', MmdbEncoder::encodeString('ok'), 0, [
        'description' => ['t' => 'map', 'v' => ['en' => ['t' => 'bytes', 'v' => 'x']]],
    ]);

    // Repeated keys in the metadata map and in description: PHP keeps the last value.
    $metaPairs = static function (array $overrides = []): array {
        $meta = array_merge([
            'binary_format_major_version' => ['t' => 'u16', 'v' => 2],
            'binary_format_minor_version' => ['t' => 'u16', 'v' => 0],
            'build_epoch' => ['t' => 'u64', 'v' => 1765843200],
            'database_type' => ['t' => 'str', 'v' => 'Synthetic-First'],
            'ip_version' => ['t' => 'u16', 'v' => 4],
            'node_count' => ['t' => 'u32', 'v' => 1],
            'record_size' => ['t' => 'u16', 'v' => 24],
        ], $overrides);
        $pairs = [];
        foreach ($meta as $key => $value) {
            $pairs[] = [MmdbEncoder::encodeString($key), MmdbEncoder::encodeTyped($value)];
        }
        return $pairs;
    };
    $makeDifference(
        'diff_meta_duplicate_key.mmdb',
        MmdbEncoder::encodeString('ok'),
        0,
        [],
        MmdbEncoder::encodeMapRaw(array_merge($metaPairs(), [
            [MmdbEncoder::encodeString('database_type'), MmdbEncoder::encodeString('Synthetic-Second')],
        ])),
    );
    $makeDifference(
        'diff_meta_duplicate_description_key.mmdb',
        MmdbEncoder::encodeString('ok'),
        0,
        [],
        MmdbEncoder::encodeMapRaw(array_merge($metaPairs(), [
            [MmdbEncoder::encodeString('description'), MmdbEncoder::encodeMapRaw([
                [MmdbEncoder::encodeString('en'), MmdbEncoder::encodeString('first')],
                [MmdbEncoder::encodeString('en'), MmdbEncoder::encodeString('second')],
            ])],
        ])),
    );

    // utf8_string and bytes decode to the same PHP string type.
    $makeDifference(
        'diff_data_invalid_utf8.mmdb',
        MmdbEncoder::encodeMapRaw([
            [MmdbEncoder::encodeString('s'), MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 2) . "\xFF\xFE"],
        ]),
    );
    $makeDifference('diff_data_bytes_key.mmdb', MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodeBytes('k'), MmdbEncoder::encodeUint16(1)],
    ]));
    $bytesKey = MmdbEncoder::encodeBytes('k');
    $makeDifference(
        'diff_data_bytes_key_pointer.mmdb',
        $bytesKey . MmdbEncoder::encodeMapRaw([[MmdbEncoder::encodePointer(0, 0), MmdbEncoder::encodeUint16(1)]]),
        strlen($bytesKey),
    );

    // Booleans and unsigned integers wider than the type's width: PHP reads any size as true and any
    // unsigned width up to 16 bytes.
    $makeDifference('diff_data_boolean_2.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_BOOLEAN, 2));
    $makeDifference('diff_data_boolean_extended.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_BOOLEAN, 65821));
    $makeDifference('diff_data_uint16_width_3.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT16, 3) . "\x01\x02\x03");
    $makeDifference(
        'diff_data_uint16_width_8.mmdb',
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT16, 8) . "\x00\x00\x00\x00\x00\x00\x00\x02",
    );
    $makeDifference(
        'diff_data_uint32_width_5.mmdb',
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT32, 5) . "\x00\x00\x00\x00\x02",
    );
    $makeDifference(
        'diff_data_uint64_width_16.mmdb',
        MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT64, 16) . str_repeat("\x00", 15) . "\x05",
    );

    // Truncated records and pointers past the data section: PHP keeps reading into the 16-byte
    // separator and the metadata.
    $makeDifference('diff_data_truncated_map_value.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_MAP, 1) . MmdbEncoder::encodeString('k'));
    $makeDifference('diff_data_truncated_uint16.mmdb', MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UINT16, 2) . "\x01");
    $truncatedString = MmdbEncoder::encodeMapRaw([
        [MmdbEncoder::encodeString('s'), MmdbEncoder::ctrlHeader(MmdbEncoder::TYPE_UTF8_STRING, 40) . 'abc'],
    ]);
    $makeDifference('diff_data_truncated_string.mmdb', $truncatedString);
    // The pointer aims at the first byte of the metadata map: the record (8 bytes) ends the data section,
    // then come the 14 marker bytes.
    $typeKey = MmdbEncoder::encodeString('database_type');
    $pointerRecord = MmdbEncoder::encodeMapRaw([[
        MmdbEncoder::encodeString('p'),
        MmdbEncoder::encodePointer(strlen($typeKey) + 8 + strlen(MmdbEncoder::METADATA_MARKER), 3),
    ]]);
    $makeDifference('diff_data_pointer_into_metadata.mmdb', $typeKey . $pointerRecord, strlen($typeKey));

    sort($files);
    return $files;
}
