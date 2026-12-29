; GameGirl DMG controller display. A post-boot ROM-only test, no boot logo.
; Rebuild from this directory with RGBDS 1.0.5:
;   rgbasm -o joypad.o joypad.asm
;   rgblink -o joypad.gb joypad.o
;   rgbfix -p 0 -t "PAD TEST" -f hg joypad.gb

DEF rP1   EQU $FF00
DEF rIF   EQU $FF0F
DEF rLCDC EQU $FF40
DEF rLY   EQU $FF44
DEF rIE   EQU $FFFF
DEF keys  EQU $C000
DEF edges EQU $C001

SECTION "VBlank", ROM0[$40]
    jp Sample
SECTION "Joypad", ROM0[$60]
    ld hl, edges
    inc [hl]
    reti

SECTION "Entry", ROM0[$100]
    jp Begin
SECTION "Program", ROM0[$150]
Begin:
    di
    ld sp, $FFFE
.wait
    ldh a, [rLY]
    cp 144
    jr c, .wait
    xor a
    ldh [rLCDC], a
    ld [keys], a
    ld [edges], a
    ldh [rP1], a ; both rows selected while the CPU sleeps
    ld hl, $FE00
    ld b, 160
.clear
    ld [hli], a
    dec b
    jr nz, .clear
    ld de, Tiles
    ld hl, $8000
    ld bc, TilesEnd - Tiles
    call Copy
    ld de, Pad
    ld hl, $9800
    ld bc, PadEnd - Pad
    call Copy
    ld de, Labels
    ld hl, $9C00
    ld bc, LabelsEnd - Labels
    call Copy
    ld de, Objects
    ld hl, $FE00
    ld bc, ObjectsEnd - Objects
    call Copy
    ld a, $E4
    ldh [$FF47], a
    ld a, $E0 ; OBJ color 1 = light, 3 = dark
    ldh [$FF48], a
    ld a, $0C ; invert the keycap on press
    ldh [$FF49], a
    ld a, 104
    ldh [$FF4A], a
    ld a, 7
    ldh [$FF4B], a
    ld a, $F3 ; Window at $9C00, BG at $9800, 8x8 objects
    ldh [rLCDC], a
    xor a
    ldh [rIF], a
    ld a, $11
    ld [rIE], a
    ei
.sleep
    halt
    jr .sleep

Copy:
    ld a, [de]
    inc de
    ld [hli], a
    dec bc
    ld a, b
    or c
    jr nz, Copy
    ret

; Sample releases as well as presses. Switch palettes during VBlank so OAM
; is writable. The main loop sleeps, so the ISR may freely use registers.
Sample:
    ld a, $20
    ldh [rP1], a
    ldh a, [rP1]
    ldh a, [rP1]
    and $0F
    ld b, a
    ld a, $10
    ldh [rP1], a
    ldh a, [rP1]
    ldh a, [rP1]
    swap a
    and $F0
    or b
    cpl
    ld [keys], a
    ld b, a
    xor a
    ldh [rP1], a
    ldh a, [rIF]
    res 4, a ; discard edges caused by the row scan itself
    ldh [rIF], a
    ld hl, $FE03
    ld de, 4
    ld c, 8
.next
    xor a
    srl b
    jr nc, .store
    ld a, $10
.store
    ld [hl], a
    add hl, de
    dec c
    jr nz, .next
    reti

; The map and objects use the names of the tiles below.
MACRO tile
    CHARMAP \1, (@ - Tiles) / 16
    dw \2, \3, \4, \5, \6, \7, \8, \9
ENDM
SECTION "Graphics", ROM0[$400]
Tiles:
    tile " ", `00000000,`00000000,`00000000,`00000000,`00000000,`00000000,`00000000,`00000000
    tile ".", `00000000,`00000000,`00000000,`00010000,`00000000,`00000000,`00000000,`00000000
    tile "-", `00000000,`00000000,`00000000,`22222222,`00000000,`00000000,`00000000,`00000000
    tile "#", `33333333,`33333333,`33333333,`33333333,`33333333,`33333333,`33333333,`33333333
    tile "1", `00000333,`00033333,`00333333,`03333333,`03333333,`33333333,`33333333,`33333333
    tile "2", `33300000,`33333000,`33333300,`33333330,`33333330,`33333333,`33333333,`33333333
    tile "3", `33333333,`33333333,`33333333,`03333333,`03333333,`00333333,`00033333,`00000333
    tile "4", `33333333,`33333333,`33333333,`33333330,`33333330,`33333300,`33333000,`33300000
    tile "(", `00003333,`00033333,`00333333,`00333333,`00333333,`00333333,`00033333,`00003333
    tile ")", `33330000,`33333000,`33333300,`33333300,`33333300,`33333300,`33333000,`33330000
    tile "+", `33333333,`33333333,`33322333,`33222233,`33222233,`33322333,`33333333,`33333333
    tile "P", `03333000,`03000300,`03000300,`03333000,`03000000,`03000000,`03000000,`00000000
    tile "A", `00333000,`03000300,`03000300,`03333300,`03000300,`03000300,`03000300,`00000000
    tile "D", `03333000,`03000300,`03000300,`03000300,`03000300,`03000300,`03333000,`00000000
    tile "T", `03333300,`00030000,`00030000,`00030000,`00030000,`00030000,`00030000,`00000000
    tile "E", `03333300,`03000000,`03000000,`03333000,`03000000,`03000000,`03333300,`00000000
    tile "S", `00333300,`03000000,`03000000,`00333000,`00000300,`00000300,`03333000,`00000000
    tile "L", `03000000,`03000000,`03000000,`03000000,`03000000,`03000000,`03333300,`00000000
    tile "C", `00333300,`03000000,`03000000,`03000000,`03000000,`03000000,`00333300,`00000000
    tile "R", `03333000,`03000300,`03000300,`03333000,`03030000,`03003000,`03000300,`00000000
    tile "^", `33333333,`33311333,`33111133,`31111113,`33311333,`33311333,`33311333,`33333333
    tile "<", `33333333,`33313333,`33113333,`31111113,`31111113,`33113333,`33313333,`33333333
    tile "a", `33111133,`31133113,`31133113,`31111113,`31133113,`31133113,`31133113,`33333333
    tile "b", `31111133,`31133113,`31133113,`31111133,`31133113,`31133113,`31111133,`33333333
    tile "=", `33333333,`33333333,`33333333,`31111113,`31111113,`33333333,`33333333,`33333333
    tile ">", `33333333,`33331333,`33331133,`31111113,`31111113,`33331133,`33331333,`33333333
    tile "v", `33333333,`33311333,`33311333,`33311333,`31111113,`33111133,`33311333,`33333333
TilesEnd:

MACRO row
    db \1
    ds 12, 0
ENDM
Pad:
    row "                    "
    row " ---- PAD TEST ---- "
    row "                    "
    row "...................."
    row "...................."
    row "...1#2.............."
    row "...###.........1#2.."
    row ".1#####2.......###.."
    row ".###+###...1#2.3#4.."
    row ".3#####4...###......"
    row "...###.....3#4......"
    row "...3#4.............."
    row "...................."
PadEnd:
Labels:
    row " ------------------ "
    row "                    "
    row "    (#)      (#)    "
    row "  SELECT    START   "
    row "                    "
LabelsEnd:

MACRO keycap
    db 16 + 8 * \2, 8 + 8 * \1, \3, 0
ENDM
Objects:
    keycap 6, 8, ">"
    keycap 2, 8, "<"
    keycap 4, 6, "^"
    keycap 4,10, "v"
    keycap 16,7, "a"
    keycap 12,9, "b"
    keycap 5,15, "="
    keycap 14,15,"="
ObjectsEnd:
