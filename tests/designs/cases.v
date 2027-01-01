// All kinds of case statements.
module cases(input clk, input [3:0] s, input [7:0] a, b, c, input [2:0] hot, output reg [7:0] full, chain,
    wild, onehot, output reg [3:0] dflt, output reg [7:0] promise, output reg [1:0] prio,
    output reg [3:0] state, output reg [7:0] total, onehot_q);
    always @* case (s[1:0]) 0: full = a; 1: full = b; 2: full = c; 3: full = a & b; endcase
    always @(s or a or b or c)
        case (s)
            4'd1, 4'd3: chain = a + b;
            4'd2: chain = a - b;
            s: chain = c;
            default: chain = 0;
        endcase
    always @* begin
        wild = 8'hee;
        casez (s)
            4'b1???: wild = a;
            4'b01?0: wild = b;
            4'b0?11: wild = c;
        endcase
    end
    always @* begin
        onehot = 0;
        case (1'b1) hot[0]: onehot = a; hot[1]: onehot = b; hot[2]: onehot = c; endcase
    end
    always @* begin dflt = 'bx; casex (s) 4'b00xx: dflt = s + 1; 4'b1x0x: dflt = ~s; endcase end
    always @* (* full_case, parallel_case *) case (s) 1: promise = a; 2: promise = b; 4: promise = c; endcase
    always @* if (hot[2]) prio = 3; else if (hot[1]) prio = 2; else prio = hot[0];
    always @(posedge clk)
        (* parallel_case, full_case *)
        case (state)
            1: begin if (hot[0]) total <= total + 1; state <= 2; end
            2: state <= hot[1] ? 4 : 1;
            4: begin total <= a; if (hot[2]) state <= 1; end
        endcase
    always @(posedge clk) (* parallel_case *)
        case (1'b1) hot[0]: onehot_q <= a; hot[1]: onehot_q <= b; default: onehot_q <= c; endcase
endmodule
