// top: wide_product
// targets: ice40up ecp5
// only simulated: product
// Products with more bits than a multiplier has. They are too large for a proof.
module wide_product (
    input [31:0] a, input [31:0] b, input signed [15:0] c, input signed [18:0] d,
    output [63:0] product, output [31:0] low_product, output signed [34:0] signed_product
);
    assign product = a * b;
    assign low_product = a * b;
    assign signed_product = c * d;
endmodule
