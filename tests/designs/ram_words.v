// top: ram_words
// targets: ecp5
// Memories for each width of the words that a block RAM of an ECP5 has.
module ram_words (
    input clk, input other, input [3:0] bytes, input we, input re,
    input [12:0] wa, input [12:0] ra, input [39:0] d,
    output reg [31:0] wide, output reg [17:0] half, output reg [4:0] group,
    output reg [1:0] four, output reg two, output [35:0] follow, output reg [8:0] constant
);
    // 36 bits, of which bytes are written on their own.
    reg [31:0] words [0:79];
    always @(posedge clk) begin
        if (bytes[0]) words[wa[6:0]][7:0] <= d[7:0];
        if (bytes[1]) words[wa[6:0]][15:8] <= d[15:8];
        if (bytes[2]) words[wa[6:0]][23:16] <= d[23:16];
        if (bytes[3]) words[wa[6:0]][31:24] <= d[31:24];
        if (re) wide <= words[ra[6:0]];
    end

    // 18 bits, read with another clock.
    reg [17:0] halves [0:519];
    always @(posedge clk) begin
        if (bytes[0]) halves[wa[9:0]][8:0] <= d[8:0];
        if (bytes[1]) halves[wa[9:0]][17:9] <= d[17:9];
    end
    always @(posedge other) half <= halves[ra[9:0]];

    // 9 bits, which start with known values.
    reg [4:0] groups [0:1029];
    integer i;
    initial for (i = 0; i < 1030; i = i + 1) groups[i] = i * 7 >> 2;
    always @(posedge clk) begin
        if (we) groups[wa[10:0]] <= d[4:0];
        if (re) group <= groups[ra[10:0]];
    end

    // 4 bits.
    reg [1:0] fours [0:2049];
    integer j;
    initial for (j = 0; j < 2050; j = j + 1) fours[j] = j * 5 >> 3;
    always @(posedge clk) begin
        if (we) fours[wa[11:0]] <= d[1:0];
        else four <= fours[wa[11:0]];
    end

    // 2 bits.
    reg twos [0:4097];
    integer k, m;
    initial for (k = 0; k < 2; k = k + 1) for (m = 0; m < 2049; m = m + 1) twos[2049 * k + m] = m * m >> 4 + k;
    always @(posedge clk) begin
        if (we) twos[wa] <= d[0];
        if (re) two <= twos[ra];
    end

    // A read that shows its element at any time.
    reg [35:0] shown [0:63];
    reg [5:0] at;
    always @(posedge clk) begin
        if (we) shown[wa[5:0]] <= d[35:0];
        at <= ra[5:0];
    end
    assign follow = shown[at];

    // Nothing writes this one.
    reg [8:0] rom [0:511];
    integer l;
    initial for (l = 0; l < 512; l = l + 1) rom[l] = l * l ^ l >> 2;
    always @(posedge clk) constant <= rom[ra[8:0]];
endmodule
