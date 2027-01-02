// Packed structures, arrays and enumerations.
package shapes;
  typedef enum logic [1:0] {IDLE, LOAD = 2'd2, DONE} state_t;
  typedef struct packed {
    logic valid;
    logic [3:0] tag;
    state_t state;
  } entry_t;
  typedef union packed {
    logic [7:0] raw;
    struct packed {
      logic [3:0] high;
      logic [3:0] low;
    } parts;
  } byte_t;
  localparam int Count = 4;
  localparam entry_t Empty = '{valid: 1'b0, state: DONE, default: '1};
endpackage

module sv_types
  import shapes::*;
#(
    parameter int unsigned Width = 8,
    parameter type word_t = logic [Width-1:0]
) (
    input logic clk,
    input logic rst_n,
    input logic [1:0] index,
    input entry_t in,
    input word_t data,
    output entry_t out,
    output logic [Count-1:0][7:0] bytes,
    output state_t state,
    output logic [3:0] nibble,
    output logic [7:0] swapped,
    output logic match
);
  entry_t [Count-1:0] entries;
  byte_t both;

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      entries <= {Count{Empty}};
    end else if (in.valid) begin
      entries[index].state <= in.state;
      entries[index].tag[index] <= in.tag[0];
      entries[0].valid <= 1'b1;
    end
  end

  always_ff @(posedge clk) begin
    if (!rst_n) state <= IDLE;
    else
      unique case (state)
        IDLE: if (in.valid) state <= LOAD;
        LOAD: state <= DONE;
        DONE: state <= IDLE;
        default: state <= IDLE;
      endcase
  end

  always_ff @(posedge clk) begin
    bytes[index][3:0] <= data[3:0];
    if (rst_n) bytes[index][7:4] <= data[Width-1-:4];
  end

  assign out = entries[index];
  assign both.raw = data;
  assign nibble = both.parts.high ^ entries[1].tag;
  assign swapped = {<<4{data}};
  assign match = in.state inside {IDLE, DONE} || data inside {[8'd10 : 8'd20], 8'b1??0_0001};
endmodule
