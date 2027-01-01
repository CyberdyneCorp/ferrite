// Tasks, loops, local variables and functions in procedures.
module procedures(input clk, input [7:0] a, b, input [2:0] n, output reg [7:0] rev, swapped, acc,
    output reg [3:0] lead, output reg [7:0] rot, output reg parity);
    localparam integer SIZE = clog2(200);
    integer i;
    function integer clog2(input integer v);
        if (v <= 1) clog2 = 0; else clog2 = 1 + clog2((v + 1) / 2);
    endfunction
    task swap(input [7:0] x, output [7:0] y);
        begin y = {x[3:0], x[7:4]}; end
    endtask
    always @* begin
        for (i = 0; i < SIZE; i = i + 1) rev[i] = a[SIZE - 1 - i];
        swap(a ^ b, swapped);
    end
    always @* begin : find
        reg done;
        done = 0;
        lead = 8;
        for (i = 7; i >= 0; i = i - 1)
            if (a[i] && !done) begin lead = 7 - i; done = 1; end
    end
    always @(posedge clk) begin
        rot = a;
        repeat (3) rot = {rot[6:0], rot[7]};
        if (n[0]) rot[n] = b[0];
        acc <= acc + rot;
        parity <= ^acc[n +: 3];
    end
endmodule
