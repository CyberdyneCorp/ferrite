// top: ram_follow
// targets: ice40 ecp5
// Memories whose reads show an element at any time, with an address from registers.
module ram_follow (
    input clk, input reset, input we, input step, input [1:0] bytes,
    input [8:0] wa, input [8:0] ra, input [15:0] d,
    output [15:0] first, output [15:0] second, output [7:0] deep, output reg [7:0] held,
    output [7:0] head, output [7:0] table_out, output reg [5:0] mixed
);
    // Two read ports, and bytes with enables of their own. One address waits, and the other has a reset.
    reg [15:0] file [0:35];
    reg [5:0] a, b;
    always @(posedge clk) begin
        if (we && bytes[0]) file[wa[5:0]][7:0] <= d[7:0];
        if (we && bytes[1]) file[wa[5:0]][15:8] <= d[15:8];
        if (step) a <= ra[5:0];
        if (reset) b <= 0;
        else b <= b + ra[5:0];
    end
    assign first = a ? file[a] : 0;
    assign second = file[b];

    // More than 256 words, so that the bits of a row are shared.
    reg [7:0] words [0:299];
    reg [8:0] at;
    always @(posedge clk) begin
        at <= ra;
        if (we) words[wa] <= d[7:0];
        // A reset of the result leaves only the address for the block RAM.
        if (reset) held <= 0;
        else held <= words[at];
    end
    assign deep = words[at];

    // A queue, whose address is part of a counter.
    reg [7:0] queue [0:31];
    reg [5:0] put, get;
    always @(posedge clk)
        if (reset) {put, get} <= 0;
        else begin
            if (we) begin
                queue[put[4:0]] <= d[7:0];
                put <= put + 1;
            end
            if (step) get <= get + 1;
        end
    assign head = queue[get[4:0]];

    // Nothing writes this one.
    reg [7:0] squares [0:127];
    reg [6:0] root;
    integer i;
    initial for (i = 0; i < 128; i = i + 1) squares[i] = (i * i) >> 3;
    always @(posedge clk) if (step) root <= ra[6:0];
    assign table_out = squares[root];

    // Starts with known values, and only some of its bits are written.
    reg [5:0] some [0:63];
    reg [5:0] where;
    integer j;
    initial for (j = 0; j < 64; j = j + 1) some[j] = 3 * j;
    always @(posedge clk) begin
        where <= ra[5:0];
        if (we) some[wa[5:0]][3:2] <= d[1:0];
    end
    always @* mixed = some[where] ^ {6{step}};
endmodule
