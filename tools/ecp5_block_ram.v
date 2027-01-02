// The block RAM of ECP5 FPGAs, which Yosys only knows as a black box. Port A writes, and port B reads words of the
// same width. tools/equiv.py refuses netlists with other settings, and sets WORDS to the number of words that the
// addresses can reach.
module DP16KD (
    input DIA0, DIA1, DIA2, DIA3, DIA4, DIA5, DIA6, DIA7, DIA8, DIA9, DIA10, DIA11, DIA12, DIA13, DIA14, DIA15, DIA16, DIA17,
    input DIB0, DIB1, DIB2, DIB3, DIB4, DIB5, DIB6, DIB7, DIB8, DIB9, DIB10, DIB11, DIB12, DIB13, DIB14, DIB15, DIB16, DIB17,
    input ADA0, ADA1, ADA2, ADA3, ADA4, ADA5, ADA6, ADA7, ADA8, ADA9, ADA10, ADA11, ADA12, ADA13,
    input ADB0, ADB1, ADB2, ADB3, ADB4, ADB5, ADB6, ADB7, ADB8, ADB9, ADB10, ADB11, ADB12, ADB13,
    input CLKA, CEA, WEA, OCEA, RSTA, CSA0, CSA1, CSA2,
    input CLKB, CEB, WEB, OCEB, RSTB, CSB0, CSB1, CSB2,
    output DOA0, DOA1, DOA2, DOA3, DOA4, DOA5, DOA6, DOA7, DOA8, DOA9, DOA10, DOA11, DOA12, DOA13, DOA14, DOA15, DOA16, DOA17,
    output DOB0, DOB1, DOB2, DOB3, DOB4, DOB5, DOB6, DOB7, DOB8, DOB9, DOB10, DOB11, DOB12, DOB13, DOB14, DOB15, DOB16, DOB17
);
    parameter WORDS = 1024;
    parameter DATA_WIDTH_A = 18;
    parameter DATA_WIDTH_B = 18;
    parameter CLKAMUX = "CLKA";
    parameter CLKBMUX = "CLKB";
    parameter REGMODE_A = "NOREG";
    parameter REGMODE_B = "NOREG";
    parameter RESETMODE = "SYNC";
    parameter GSR = "DISABLED";
    parameter [319:0] INITVAL_00 = 320'bx;
    parameter [319:0] INITVAL_01 = 320'bx;
    parameter [319:0] INITVAL_02 = 320'bx;
    parameter [319:0] INITVAL_03 = 320'bx;
    parameter [319:0] INITVAL_04 = 320'bx;
    parameter [319:0] INITVAL_05 = 320'bx;
    parameter [319:0] INITVAL_06 = 320'bx;
    parameter [319:0] INITVAL_07 = 320'bx;
    parameter [319:0] INITVAL_08 = 320'bx;
    parameter [319:0] INITVAL_09 = 320'bx;
    parameter [319:0] INITVAL_0A = 320'bx;
    parameter [319:0] INITVAL_0B = 320'bx;
    parameter [319:0] INITVAL_0C = 320'bx;
    parameter [319:0] INITVAL_0D = 320'bx;
    parameter [319:0] INITVAL_0E = 320'bx;
    parameter [319:0] INITVAL_0F = 320'bx;
    parameter [319:0] INITVAL_10 = 320'bx;
    parameter [319:0] INITVAL_11 = 320'bx;
    parameter [319:0] INITVAL_12 = 320'bx;
    parameter [319:0] INITVAL_13 = 320'bx;
    parameter [319:0] INITVAL_14 = 320'bx;
    parameter [319:0] INITVAL_15 = 320'bx;
    parameter [319:0] INITVAL_16 = 320'bx;
    parameter [319:0] INITVAL_17 = 320'bx;
    parameter [319:0] INITVAL_18 = 320'bx;
    parameter [319:0] INITVAL_19 = 320'bx;
    parameter [319:0] INITVAL_1A = 320'bx;
    parameter [319:0] INITVAL_1B = 320'bx;
    parameter [319:0] INITVAL_1C = 320'bx;
    parameter [319:0] INITVAL_1D = 320'bx;
    parameter [319:0] INITVAL_1E = 320'bx;
    parameter [319:0] INITVAL_1F = 320'bx;
    parameter [319:0] INITVAL_20 = 320'bx;
    parameter [319:0] INITVAL_21 = 320'bx;
    parameter [319:0] INITVAL_22 = 320'bx;
    parameter [319:0] INITVAL_23 = 320'bx;
    parameter [319:0] INITVAL_24 = 320'bx;
    parameter [319:0] INITVAL_25 = 320'bx;
    parameter [319:0] INITVAL_26 = 320'bx;
    parameter [319:0] INITVAL_27 = 320'bx;
    parameter [319:0] INITVAL_28 = 320'bx;
    parameter [319:0] INITVAL_29 = 320'bx;
    parameter [319:0] INITVAL_2A = 320'bx;
    parameter [319:0] INITVAL_2B = 320'bx;
    parameter [319:0] INITVAL_2C = 320'bx;
    parameter [319:0] INITVAL_2D = 320'bx;
    parameter [319:0] INITVAL_2E = 320'bx;
    parameter [319:0] INITVAL_2F = 320'bx;
    parameter [319:0] INITVAL_30 = 320'bx;
    parameter [319:0] INITVAL_31 = 320'bx;
    parameter [319:0] INITVAL_32 = 320'bx;
    parameter [319:0] INITVAL_33 = 320'bx;
    parameter [319:0] INITVAL_34 = 320'bx;
    parameter [319:0] INITVAL_35 = 320'bx;
    parameter [319:0] INITVAL_36 = 320'bx;
    parameter [319:0] INITVAL_37 = 320'bx;
    parameter [319:0] INITVAL_38 = 320'bx;
    parameter [319:0] INITVAL_39 = 320'bx;
    parameter [319:0] INITVAL_3A = 320'bx;
    parameter [319:0] INITVAL_3B = 320'bx;
    parameter [319:0] INITVAL_3C = 320'bx;
    parameter [319:0] INITVAL_3D = 320'bx;
    parameter [319:0] INITVAL_3E = 320'bx;
    parameter [319:0] INITVAL_3F = 320'bx;

    wire [13:0] to = {ADA13, ADA12, ADA11, ADA10, ADA9, ADA8, ADA7, ADA6, ADA5, ADA4, ADA3, ADA2, ADA1, ADA0};
    wire [13:0] from = {ADB13, ADB12, ADB11, ADB10, ADB9, ADB8, ADB7, ADB6, ADB5, ADB4, ADB3, ADB2, ADB1, ADB0};
    wire [35:0] data = {DIB17, DIB16, DIB15, DIB14, DIB13, DIB12, DIB11, DIB10, DIB9, DIB8, DIB7, DIB6, DIB5, DIB4, DIB3, DIB2, DIB1, DIB0, DIA17, DIA16, DIA15, DIA14, DIA13, DIA12, DIA11, DIA10, DIA9, DIA8, DIA7, DIA6, DIA5, DIA4, DIA3, DIA2, DIA1, DIA0};

    // The bits of the address below this one do not choose a word.
    localparam SHIFT = DATA_WIDTH_A == 36 ? 5 : DATA_WIDTH_A == 18 ? 4 : DATA_WIDTH_A == 9 ? 3 :
        DATA_WIDTH_A == 4 ? 2 : DATA_WIDTH_A == 2 ? 1 : 0;
    reg [DATA_WIDTH_A-1:0] memory [0:WORDS-1];

    // There are 20 bits for each row, of which 18 are in use. They are two groups of 9 bits. Words of up to 9 bits
    // share a group, and words of 36 bits take two rows.
    localparam [20479:0] CONTENT = {INITVAL_3F, INITVAL_3E, INITVAL_3D, INITVAL_3C, INITVAL_3B, INITVAL_3A, INITVAL_39, INITVAL_38, INITVAL_37, INITVAL_36, INITVAL_35, INITVAL_34, INITVAL_33, INITVAL_32, INITVAL_31, INITVAL_30, INITVAL_2F, INITVAL_2E, INITVAL_2D, INITVAL_2C, INITVAL_2B, INITVAL_2A, INITVAL_29, INITVAL_28, INITVAL_27, INITVAL_26, INITVAL_25, INITVAL_24, INITVAL_23, INITVAL_22, INITVAL_21, INITVAL_20, INITVAL_1F, INITVAL_1E, INITVAL_1D, INITVAL_1C, INITVAL_1B, INITVAL_1A, INITVAL_19, INITVAL_18, INITVAL_17, INITVAL_16, INITVAL_15, INITVAL_14, INITVAL_13, INITVAL_12, INITVAL_11, INITVAL_10, INITVAL_0F, INITVAL_0E, INITVAL_0D, INITVAL_0C, INITVAL_0B, INITVAL_0A, INITVAL_09, INITVAL_08, INITVAL_07, INITVAL_06, INITVAL_05, INITVAL_04, INITVAL_03, INITVAL_02, INITVAL_01, INITVAL_00};
    genvar i;
    generate
        // Each parameter has 16 rows. Yosys takes much longer for a single loop over all words.
        for (i = 0; i < 64 && (i * 256 >> SHIFT) < WORDS; i = i + 1) begin : rows
            localparam [319:0] PART = CONTENT[320 * i +: 320];
            localparam FIRST = i * 256 >> SHIFT;
            integer at;
            if (PART === 320'bx) begin
            end else if (DATA_WIDTH_A == 36) begin
                initial for (at = 0; at < 8 && FIRST + at < WORDS; at = at + 1)
                    memory[FIRST + at] = {PART[40 * at + 20 +: 18], PART[40 * at +: 18]};
            end else if (DATA_WIDTH_A == 18) begin
                initial for (at = 0; at < 16 && FIRST + at < WORDS; at = at + 1) memory[FIRST + at] = PART[20 * at +: 18];
            end else begin
                // 32 groups, of which two are in a row.
                initial for (at = 0; at < (256 >> SHIFT) && FIRST + at < WORDS; at = at + 1)
                    memory[FIRST + at] = PART[10 * (at >> 3 - SHIFT) - (at >> 3 - SHIFT) % 2 + (at << SHIFT) % 8 +: DATA_WIDTH_A];
            end
        end

        for (i = 0; i < DATA_WIDTH_A; i = i + 1) begin : bits
            // Words of at least 18 bits have an enable for each group.
            wire enable = DATA_WIDTH_A < 18 || to[i / 9];
            always @(posedge CLKA) if (CEA && WEA && enable) memory[to >> SHIFT][i] <= data[i];
        end
    endgenerate

    // What a read gives for bits that are written at the same moment is not known. tools/equiv.py takes care of that.
    reg [DATA_WIDTH_A-1:0] q;
    always @(posedge CLKB) if (CEB) q <= memory[from >> SHIFT];
    wire [35:0] word = DATA_WIDTH_A == 36 ? q : {18'bx, q};
    assign {DOB17, DOB16, DOB15, DOB14, DOB13, DOB12, DOB11, DOB10, DOB9, DOB8, DOB7, DOB6, DOB5, DOB4, DOB3, DOB2, DOB1, DOB0, DOA17, DOA16, DOA15, DOA14, DOA13, DOA12, DOA11, DOA10, DOA9, DOA8, DOA7, DOA6, DOA5, DOA4, DOA3, DOA2, DOA1, DOA0} = DATA_WIDTH_A == 36 ? word : {word[17:0], 18'bx};
endmodule
