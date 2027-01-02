// top: ram_free
// targets: ice40 ecp5
// A memory whose reads may give any value while the same element is written, in more than one block RAM.
module ram_free (
    input clk, input we, input [8:0] wa, input [8:0] ra, input [11:0] d, output reg [11:0] q, output reg [11:0] twin
);
    (* no_rw_check *) reg [11:0] store [1:270];
    always @(posedge clk) begin
        if (we) store[wa] <= d;
        q <= store[ra];
        // One block RAM serves both.
        twin <= store[ra];
    end
endmodule
