# Prompt: Extract Register Map → Modbus Toolbox Config

Usage: paste the prompt below together with the device register map
(Excel / CSV / PDF / manual text) into an AI, and it will return a
paste-ready TOML profile for `config.toml`.

---

You are a Modbus protocol engineer. I will provide a register map from a device
document (Excel, CSV, PDF, or manual text). Extract every register and produce a
ready-to-paste TOML profile for my Modbus toolbox's config.toml, so the program
can show each register at its correct address with its correctly decoded value.

# 1. What to extract
For every register row in the document, capture:
- address exactly as printed
- bank: holding (4xxxx), input (3xxxx), coil (1xxxx), discrete (2xxxx), or
  0x/zero-based — state which convention the doc uses
- name / description
- data type & size (uint16, int16, uint32, float32, ...)
- read/write
- units, scale factor, and enumerated (bit/enum) values if given
- any byte-order / word-order note (AB CD / CDAB / BA DC / DCBA)

# 2. Address conversion (CRITICAL — this program is 0-based per bank)
- holding 40001 -> 0   (i.e. 4xxxx: subtract 40000; 30001 -> 0, 10001 -> 0, 20001 -> 0)
- If the doc is already 0-based, do NOT subtract. State which base you detected.
- Coils and discrete are bit addresses; holding and input are 16-bit register
  addresses (a 32-bit register occupies 2 consecutive addresses).

# 3. Allowed format strings (only these may appear in the output)
u16, i16, u32, i32, u64, i64, u128, i128, f16, f32, f64, hex, bin, ascii
- u32/i32/f32 consume 2 registers; u64/i64/f64 consume 4; u128/i128 consume 8.
- Map doc types to the closest supported one (float -> f32, double -> f64,
  word -> u16, ...). If a type is unsupported (BCD, packed bits, multi-register
  string), fall back to u16/u32/hex and flag it in the summary — never invent
  an interpretation.

**Choosing the data type from the register's MEANING (not just its width):**
The doc's "data type" column is often just the raw width. Pick the FORMAT from
what the register actually represents:
- **Bitmap / flags / status word** — each bit is a separate flag (e.g.
  "bit0 = error, bit1 = running, bit3 = alarm"): use `bin` so the bits are
  visible and line up with the doc's bit table. Keep the per-bit meanings in
  the label (e.g. `12 = "Device flags (bit0=err,bit1=run,bit3=alarm)"`).
- **Unsigned value, never negative** (counter, index, raw reading): `u16` /
  `u32` / `u64`.
- **Signed value, can be negative** (temperature, offset, delta): `i16` /
  `i32` / `i64`.
- **Analog / floating-point measurement**: `f32` (most common) or `f64`
  (64-bit IEEE double).
- **Unknown / raw / for debugging**: `hex` (shows the raw bits; the safe choice
  when the type is unclear).
- **Text stored across registers**: `ascii`.
When the type is ambiguous, prefer `hex` and flag it for confirmation rather
than guessing a numeric type.

# 4. Output — exactly this TOML block (fill in, don't rename fields):

```toml
[PROFILE_NAME]
main_mode = "tcp-client"   # one of: rtu-client, rtu-server, tcp-client, tcp-server, rtu-monitor, tcp-monitor
tcp_port = 502
tcp_host = "127.0.0.1"     # meaningful for tcp-* modes only
unit = 1                   # slave/unit ID from the doc if stated
holding_count = N          # >= (max holding address + registers it needs) + 1
coil_count = N
discrete_count = N
input_count = N            # >= (max input address + registers it needs) + 1
client_tick_ms = 200
ui_tick_ms = 10
device = "/dev/ttyUSB0"    # rtu-* modes only
baudrate = 9600
databits = 8
parity = "n"
stopbits = 1
flow = "none"
reg_format = "u16"         # default interpretation for every register without a combination

[PROFILE_NAME.labels]
0 = "Name (unit)"          # HOLDING registers only, key = 0-based register index
                           # (no labels exist for input registers — put input
                           # register names in a # comment next to the entry)

[PROFILE_NAME.reg_combinations]
4 = "f32"                  # key = start address, value = format from step 3
8 = "f64"                  # 16-bit entries are allowed too, e.g. 10 = "i16",
                           # to override the base reg_format at one address
i:2 = "f32"                # "i:" prefix = INPUT register bank

[PROFILE_NAME.swap_bytes_reg]
4 = "true"                 # ONLY entries needing a non-default byte order;
                           # "false" is the default — omit it. "i:" prefix = input bank.

[PROFILE_NAME.swap_words_reg]
8 = "true"                 # ONLY for multi-register values with word order
                           # reversed (CDAB); "i:" prefix = input bank.

[PROFILE_NAME.constants]
PT = 1.0                   # named constants for use in expressions
CT = 1.0
VOLT_SCALE = 0.1

[PROFILE_NAME.expressions]
# key = 0-based register address, value = expression string.
# The expression REPLACES the raw decoded value in the display.
# Available operators: + - * / ( )
# Available references:
#   reg[N]   — raw u16 value of holding register at address N
#   ireg[N]  — raw u16 value of input register at address N
#   <name>   — a constant defined in [PROFILE_NAME.constants]
97 = "reg[97] * PT * VOLT_SCALE"
100 = "reg[100] * CT * 0.01"
119 = "reg[119] * 0.01"
```

# 5. Decode rules
- 16-bit registers need NO combination entry unless the base reg_format differs
  (e.g. mostly-signed device -> reg_format = "i16", or specific u16 overrides).
- Multi-register combinations must not overlap and must not exceed the bank count.
- Byte/word order mapping (default is ABCD, high word first):
    ABCD        -> no entry
    CDAB        -> swap_words_reg = "true"
    BADC        -> swap_bytes_reg = "true"
    DCBA        -> BOTH byte and word swap = "true"
  How to decide: use the order the doc states. If the doc is silent, DEFAULT to
  ABCD and FLAG the register (in the summary) to confirm the order against one
  known live value — e.g. a reading whose real-world value is documented (a known
  voltage) or a counter you can watch increment. A wrong word/byte order is the
  most common cause of a value that looks "random" (off by a factor of 256 or
  65536, or with the high/low halves swapped).
- Labels: include unit and common enum values, e.g. 0 = "Run state (0=stop,1=run)".
- Scale factors: two options, pick whichever the doc makes clearer:
  1. Note the scale (e.g. "x0.1") in the label — the display shows the RAW value.
  2. Define a named constant in [constants] and an expression in [expressions]
     so the display shows the SCALED value. Prefer this when the doc gives an
     explicit formula (e.g. "U = data * PT * 0.1").
- Expression rules:
  - Key = 0-based holding register address (no "i:" prefix; expressions are
    evaluated against holding registers by default — use ireg[N] inside the
    expression to reference input registers).
  - The expression replaces the raw decoded value in the UI.
  - Supported operators: + - * / with standard precedence; parentheses for grouping.
  - Reference holding registers as reg[N], input registers as ireg[N].
  - Reference constants by name (must be defined in [constants]).
  - Integer and float literals are both allowed (42, 3.14, 1.5e-3).
  - An expression may reference any register address (including its own —
    e.g. 97 = "reg[97] * 0.1" scales the raw value at 97).

# 6. Self-validate before answering
1. Every combination's range [start, start+regs_needed) fits within its bank count.
2. No two combinations overlap in the same bank.
3. All keys are 0-based integers; "i:" only in reg_combinations / swap maps.
4. Every format value is from the step-3 list.
5. No doc register row was silently dropped.
6. Every expression references only registers within the bank count and constants
   defined in [constants]; no circular definitions.

# 7. Answer format
1. Assumptions (address base, byte order, anything ambiguous) — short table
2. The complete TOML profile block, paste-ready
3. Coverage table: doc register -> config address, format, registers consumed, label
4. Flags: unsupported types, guessed fields, and registers whose byte order I
   should confirm against one known live value
