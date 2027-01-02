// PicoRV32 with three pins. Its ports are too many for the packages of iCE40 FPGAs, so its inputs come from
// a shift register, and its outputs are stored and then reduced to one bit. Outputs that are unknown without
// the options of the core are left out, as they would make that bit unknown. With the macro FAST_MUL, the core
// multiplies in hardware.
module picorv32_serial(input clk, input in, output reg out);
  reg [100:0] inputs;
  wire [237:0] outputs;
  reg [237:0] stored;
  always @(posedge clk) begin
    inputs <= {inputs, in};
    stored <= outputs;
    out <= ^stored;
  end
  // The multiplier takes most of its chip area, unless the FPGA has cells for it.
`ifdef FAST_MUL
  localparam MULTIPLY = 1;
`else
  localparam MULTIPLY = 0;
`endif
  picorv32 #(.ENABLE_FAST_MUL(MULTIPLY)) core (
    .clk(clk), .resetn(inputs[0]), .mem_ready(inputs[1]), .pcpi_wr(inputs[2]), .pcpi_wait(inputs[3]),
    .mem_rdata(inputs[35:4]), .pcpi_rd(inputs[67:36]), .irq(inputs[99:68]), .pcpi_ready(inputs[100]),
    .trap(outputs[0]), .mem_valid(outputs[1]), .mem_instr(outputs[2]), .mem_addr(outputs[34:3]),
    .mem_wdata(outputs[66:35]), .mem_wstrb(outputs[70:67]), .mem_la_read(outputs[71]),
    .mem_la_write(outputs[72]), .mem_la_addr(outputs[104:73]), .mem_la_wdata(outputs[136:105]),
    .mem_la_wstrb(outputs[140:137]), .pcpi_valid(outputs[141]), .pcpi_insn(),
    .pcpi_rs1(outputs[173:142]), .pcpi_rs2(outputs[205:174]), .eoi(outputs[237:206])
  );
endmodule
