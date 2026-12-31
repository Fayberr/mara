struct Globals {
    float2 size;
    float2 origin;
};

struct Shape {
    float4 rect;
    float4 rx;
    float4 ry;
    float smoothness;
    int _end_pad_0;
    int _end_pad_1;
    int _end_pad_2;
};

struct Edge {
    float distance_;
    int _pad1_0;
    float2 n;
    float curve;
    int _end_pad_0;
};

struct Corner {
    int i;
    float x;
    float y;
};

struct Level {
    int2 origin;
    int2 size;
    float4 source;
};

struct Sample {
    float2 p;
    int2 size;
    float4 source;
    uint2 extend;
    bool nearest;
    float lod;
    uint levels;
    int _pad7_0;
    int2 offset;
};

struct GradSample {
    float4 value;
    uint4 exact;
    bool is_exact;
    int _end_pad_0;
    int _end_pad_1;
    int _end_pad_2;
};

struct Instance {
    float4 bounds : LOC0;
    float4 rect : LOC1;
    float4 rx : LOC2;
    float4 ry : LOC3;
    float4 m : LOC4;
    float4 t : LOC5;
    float4 color : LOC6;
    float4 p : LOC7;
    float4 q : LOC8;
    uint4 ids : LOC9;
};

struct Varyings {
    float4 position : SV_Position;
    nointerpolation float4 rect : LOC0;
    nointerpolation float4 rx : LOC1;
    nointerpolation float4 ry : LOC2;
    nointerpolation float4 m : LOC3;
    nointerpolation float4 t : LOC4;
    nointerpolation float4 color : LOC5;
    nointerpolation float4 p : LOC6;
    nointerpolation float4 q : LOC7;
    nointerpolation uint4 ids : LOC8;
};

struct Pixel {
    float4 color;
    float4 mask;
};

struct Sides {
    int first;
    int second;
    float weight;
};

struct Outputs {
    float4 color : SV_Target0;
    float4 mask : SV_Target1;
};

static const uint DATA_WIDTH = 1024u;
static const uint NONE = 4294967295u;
static const float TAU = 6.2831855;
static const uint KIND_FILL = 0u;
static const uint KIND_BORDER = 1u;
static const uint KIND_SHADOW = 2u;
static const uint KIND_GLYPH = 3u;
static const uint KIND_GLYPH_AFFINE = 4u;
static const uint KIND_IMAGE = 5u;
static const uint KIND_MASK = 6u;
static const uint ONE_BRUSH = 256u;
static const uint INSET = 512u;
static const uint HARD = 1024u;
static const uint LCD = 2048u;
static const uint NEAREST = 4096u;
static const uint DASHED = 8192u;
static const uint DOTTED = 16384u;
static const uint FORMAT_LCD = 32768u;
static const uint FORMAT_BGRA = 65536u;
static const uint LARGE = 131072u;
static const uint FILL = 262144u;
static const uint IMAGE_FILL = 524288u;
static const uint CORNER = 1048576u;

cbuffer globals : register(b0) { Globals globals; }
Texture2D<float4> data_tex : register(t1);
Texture2D<float4> mask_atlas : register(t2);
Texture2D<float4> image_tex : register(t3);
Texture2D<float4> color_atlas : register(t4);

struct VertexOutput_vs_main {
    nointerpolation float4 rect : LOC0;
    nointerpolation float4 rx_2 : LOC1;
    nointerpolation float4 ry_2 : LOC2;
    nointerpolation float4 m_3 : LOC3;
    nointerpolation float4 t_9 : LOC4;
    nointerpolation float4 color_3 : LOC5;
    nointerpolation float4 p_11 : LOC6;
    nointerpolation float4 q_2 : LOC7;
    nointerpolation uint4 ids : LOC8;
    float4 position : SV_Position;
};

struct FragmentInput_fs_main {
    nointerpolation float4 rect_1 : LOC0;
    nointerpolation float4 rx_3 : LOC1;
    nointerpolation float4 ry_3 : LOC2;
    nointerpolation float4 m_4 : LOC3;
    nointerpolation float4 t_10 : LOC4;
    nointerpolation float4 color_4 : LOC5;
    nointerpolation float4 p_12 : LOC6;
    nointerpolation float4 q_3 : LOC7;
    nointerpolation uint4 ids_1 : LOC8;
    float4 position_1 : SV_Position;
};

uint naga_mod(uint lhs, uint rhs) {
    return lhs % (rhs == 0u ? 1u : rhs);
}

uint naga_div(uint lhs, uint rhs) {
    return lhs / (rhs == 0u ? 1u : rhs);
}

float4 data(uint i_1)
{
    float4 _e10 = data_tex.Load(int3(int2(int(naga_mod(i_1, DATA_WIDTH)), int(naga_div(i_1, DATA_WIDTH))), int(0)));
    return _e10;
}

uint naga_f2u32(float value) {
    return uint(clamp(value, 0.0, 4294967000.0));
}

uint index_of(float v_1)
{
    if ((v_1 < 0.0)) {
        return NONE;
    }
    return naga_f2u32(v_1);
}

uint4 naga_f2u32(float4 value) {
    return uint4(clamp(value, 0.0, 4294967000.0));
}

uint4 bytes(float4 v_2)
{
    return naga_f2u32(((clamp(v_2, (0.0).xxxx, (1.0).xxxx) * 255.0) + (0.5).xxxx));
}

uint byte(float v_3)
{
    return naga_f2u32(((clamp(v_3, 0.0, 1.0) * 255.0) + 0.5));
}

uint mul255_(uint a, uint b)
{
    uint v_18 = ((a * b) + 128u);
    return ((v_18 + (v_18 >> 8u)) >> 8u);
}

uint4 scale_px(uint4 p, uint a_1)
{
    uint4 v_19 = ((p * a_1) + (128u).xxxx);
    return ((v_19 + (v_19 >> (8u).xxxx)) >> (8u).xxxx);
}

float4 to_unorm(uint4 p_1)
{
    return (float4(p_1) / (255.0).xxxx);
}

uint4 pack_premul(float4 v_4)
{
    const uint4 _e1 = bytes(v_4);
    return uint4(min(_e1.x, _e1.w), min(_e1.y, _e1.w), min(_e1.z, _e1.w), _e1.w);
}

bool is_rect(Shape s)
{
    bool local = (bool)0;

    if (!(all((s.rx == (0.0).xxxx)))) {
        local = all((s.ry == (0.0).xxxx));
    } else {
        local = true;
    }
    bool _e15 = local;
    return _e15;
}

Corner ConstructCorner(int arg0, float arg1, float arg2) {
    Corner ret = (Corner)0;
    ret.i = arg0;
    ret.x = arg1;
    ret.y = arg2;
    return ret;
}

Corner corner_of(Shape s_1, float2 p_2)
{
    bool local_1 = (bool)0;
    bool local_2 = (bool)0;
    bool local_3 = (bool)0;
    bool local_4 = (bool)0;
    bool local_5 = (bool)0;
    bool local_6 = (bool)0;
    bool local_7 = (bool)0;
    bool local_8 = (bool)0;

    float l_3 = (p_2.x - s_1.rect.x);
    float t_11 = (p_2.y - s_1.rect.y);
    float r_3 = ((s_1.rect.x + s_1.rect.z) - p_2.x);
    float b_4 = ((s_1.rect.y + s_1.rect.w) - p_2.y);
    if ((l_3 < s_1.rx.x)) {
        local_1 = (t_11 < s_1.ry.x);
    } else {
        local_1 = false;
    }
    bool _e33 = local_1;
    if (_e33) {
        local_2 = ((s_1.rx.x * s_1.ry.x) > 0.0);
    } else {
        local_2 = false;
    }
    bool _e44 = local_2;
    if (_e44) {
        const Corner corner_2 = ConstructCorner(int(0), (s_1.rx.x - l_3), (s_1.ry.x - t_11));
        return corner_2;
    }
    if ((r_3 < s_1.rx.y)) {
        local_3 = (t_11 < s_1.ry.y);
    } else {
        local_3 = false;
    }
    bool _e62 = local_3;
    if (_e62) {
        local_4 = ((s_1.rx.y * s_1.ry.y) > 0.0);
    } else {
        local_4 = false;
    }
    bool _e73 = local_4;
    if (_e73) {
        const Corner corner_3 = ConstructCorner(int(1), (s_1.rx.y - r_3), (s_1.ry.y - t_11));
        return corner_3;
    }
    if ((r_3 < s_1.rx.z)) {
        local_5 = (b_4 < s_1.ry.z);
    } else {
        local_5 = false;
    }
    bool _e91 = local_5;
    if (_e91) {
        local_6 = ((s_1.rx.z * s_1.ry.z) > 0.0);
    } else {
        local_6 = false;
    }
    bool _e102 = local_6;
    if (_e102) {
        const Corner corner_4 = ConstructCorner(int(2), (s_1.rx.z - r_3), (s_1.ry.z - b_4));
        return corner_4;
    }
    if ((l_3 < s_1.rx.w)) {
        local_7 = (b_4 < s_1.ry.w);
    } else {
        local_7 = false;
    }
    bool _e120 = local_7;
    if (_e120) {
        local_8 = ((s_1.rx.w * s_1.ry.w) > 0.0);
    } else {
        local_8 = false;
    }
    bool _e131 = local_8;
    if (_e131) {
        const Corner corner_5 = ConstructCorner(int(3), (s_1.rx.w - l_3), (s_1.ry.w - b_4));
        return corner_5;
    }
    const Corner corner_6 = ConstructCorner(int(-1), 0.0, 0.0);
    return corner_6;
}

float2 corner_sign(int i_2)
{
    bool local_9 = (bool)0;

    if (!((i_2 == int(1)))) {
        local_9 = (i_2 == int(2));
    } else {
        local_9 = true;
    }
    bool _e9 = local_9;
    float sx = (_e9 ? 1.0 : -1.0);
    float sy = ((i_2 >= int(2)) ? 1.0 : -1.0);
    return float2(sx, sy);
}

float cubic_axis(float t, float k)
{
    return ((1.0 + ((((3.0 * k) - 3.0) * t) * t)) + ((((2.0 - (3.0 * k)) * t) * t) * t));
}

float cubic_tangent(float t_1, float k_1)
{
    return (t_1 * (((6.0 * k_1) - 6.0) + ((6.0 - (9.0 * k_1)) * t_1)));
}

float corner_control(float smoothness)
{
    return (0.5522848 + (0.3567723 * smoothness));
}

Edge ConstructEdge(float arg0, float2 arg1, float arg2) {
    Edge ret = (Edge)0;
    ret.distance_ = arg0;
    ret.n = arg1;
    ret.curve = arg2;
    return ret;
}

Edge corner_edge(Shape s_2, Corner c)
{
    bool local_10 = (bool)0;
    float t_2 = (float)0;
    int i_3 = int(0);

    float rx_4 = s_2.rx[min(uint(c.i), 3u)];
    float ry_4 = s_2.ry[min(uint(c.i), 3u)];
    const float2 _e9 = corner_sign(c.i);
    float x_6 = c.x;
    float y_6 = c.y;
    if ((s_2.smoothness == 0.0)) {
        local_10 = (rx_4 == ry_4);
    } else {
        local_10 = false;
    }
    bool _e19 = local_10;
    if (_e19) {
        float len_1 = sqrt(((x_6 * x_6) + (y_6 * y_6)));
        const Edge edge_2 = ConstructEdge((len_1 - rx_4), float2(((_e9.x * x_6) / len_1), ((_e9.y * y_6) / len_1)), (1.0 / rx_4));
        return edge_2;
    }
    float u_2 = (x_6 / rx_4);
    float v_20 = (y_6 / ry_4);
    const float _e38 = corner_control(s_2.smoothness);
    t_2 = (v_20 / (u_2 + v_20));
    bool loop_init = true;
    [loop] while(true) {
        if (!loop_init) {
            int _e72 = i_3;
            i_3 = asint(asuint(_e72) + asuint(int(1)));
        }
        loop_init = false;
        int _e44 = i_3;
        if ((_e44 < int(5))) {
        } else {
            break;
        }
        {
            float _e47 = t_2;
            const float _e50 = cubic_axis((1.0 - _e47), _e38);
            float _e52 = t_2;
            const float _e53 = cubic_axis(_e52, _e38);
            float f = ((_e50 * u_2) - (_e53 * v_20));
            float _e56 = t_2;
            const float _e59 = cubic_tangent((1.0 - _e56), _e38);
            float _e62 = t_2;
            const float _e63 = cubic_tangent(_e62, _e38);
            float derivative = ((-(_e59) * u_2) - (_e63 * v_20));
            float _e66 = t_2;
            t_2 = clamp((_e66 - (f / derivative)), 0.0, 1.0);
        }
    }
    float _e75 = t_2;
    const float _e76 = cubic_tangent(_e75, _e38);
    float dx = (-(_e76) * rx_4);
    float _e79 = t_2;
    const float _e82 = cubic_tangent((1.0 - _e79), _e38);
    float dy_1 = (-(_e82) * ry_4);
    float len_2 = max(sqrt(((dx * dx) + (dy_1 * dy_1))), 1.1754944e-38);
    float nx = (dy_1 / len_2);
    float ny = (dx / len_2);
    float _e93 = t_2;
    const float _e94 = cubic_axis(_e93, _e38);
    float _e98 = t_2;
    const float _e101 = cubic_axis((1.0 - _e98), _e38);
    float d = (((x_6 - (_e94 * rx_4)) * nx) + ((y_6 - (_e101 * ry_4)) * ny));
    float _e116 = t_2;
    float second_1 = (((6.0 * _e38) - 6.0) + ((2.0 * (6.0 - (9.0 * _e38))) * _e116));
    float _e129 = t_2;
    float other_1 = (((6.0 * _e38) - 6.0) + ((2.0 * (6.0 - (9.0 * _e38))) * (1.0 - _e129)));
    float _e136 = t_2;
    const float _e139 = cubic_tangent((1.0 - _e136), _e38);
    float cross_ = (((dx * other_1) * ry_4) + (((_e139 * ry_4) * second_1) * rx_4));
    const Edge edge_3 = ConstructEdge(d, float2((_e9.x * nx), (_e9.y * ny)), (abs(cross_) / ((len_2 * len_2) * len_2)));
    return edge_3;
}

Edge shape_edge(Shape s_3, float2 p_3)
{
    Edge edge = (Edge)0;

    const Corner _e2 = corner_of(s_3, p_3);
    if ((_e2.i >= int(0))) {
        const Edge _e6 = corner_edge(s_3, _e2);
        const Edge edge_4 = _e6;
        return edge_4;
    }
    edge = ConstructEdge((s_3.rect.y - p_3.y), float2(0.0, -1.0), 0.0);
    float right = (p_3.x - (s_3.rect.x + s_3.rect.z));
    float _e25 = edge.distance_;
    if ((right > _e25)) {
        edge = ConstructEdge(right, float2(1.0, 0.0), 0.0);
    }
    float bottom = (p_3.y - (s_3.rect.y + s_3.rect.w));
    float _e40 = edge.distance_;
    if ((bottom > _e40)) {
        edge = ConstructEdge(bottom, float2(0.0, 1.0), 0.0);
    }
    float left = (s_3.rect.x - p_3.x);
    float _e52 = edge.distance_;
    if ((left > _e52)) {
        edge = ConstructEdge(left, float2(-1.0, 0.0), 0.0);
    }
    Edge _e59 = edge;
    const Edge edge_5 = _e59;
    return edge_5;
}

float half_plane(float distance_, float x, float y)
{
    float tail = 0.0;
    bool local_11 = (bool)0;

    float a_5 = max(x, y);
    float b_5 = min(x, y);
    float t_12 = (((a_5 + b_5) * 0.5) - abs(distance_));
    if (!((a_5 == 0.0))) {
        local_11 = (t_12 <= 0.0);
    } else {
        local_11 = true;
    }
    bool _e20 = local_11;
    if (_e20) {
        tail = 0.0;
    } else {
        if ((t_12 < b_5)) {
            tail = ((t_12 * t_12) / ((2.0 * a_5) * b_5));
        } else {
            tail = ((t_12 - (b_5 * 0.5)) / a_5);
        }
    }
    if ((distance_ <= 0.0)) {
        float _e34 = tail;
        return (1.0 - _e34);
    }
    float _e37 = tail;
    return _e37;
}

float edge_coverage(Edge e, float4 m)
{
    bool local_12 = (bool)0;

    float x_7 = abs(((e.n.x * m.x) + (e.n.y * m.y)));
    float y_7 = abs(((e.n.x * m.z) + (e.n.y * m.w)));
    const float _e23 = half_plane(e.distance_, x_7, y_7);
    if (!((_e23 <= 0.0))) {
        local_12 = (_e23 >= 1.0);
    } else {
        local_12 = true;
    }
    bool _e32 = local_12;
    if (_e32) {
        return _e23;
    }
    float scale_1 = max(x_7, y_7);
    float chord = (length(float2(x_7, y_7)) / max(scale_1, 1e-6));
    float bend = (e.curve * length(m.xy));
    return max((_e23 - ((((min(bend, 1.0) * chord) * chord) * chord) / 24.0)), 0.0);
}

float corner_cut(float2 lo, float2 hi, float r)
{
    bool local_13 = (bool)0;

    float2 a_6 = clamp(lo, (0.0).xx, (r).xx);
    float2 b_6 = clamp(hi, (0.0).xx, (r).xx);
    if (!((b_6.x <= a_6.x))) {
        local_13 = (b_6.y <= a_6.y);
    } else {
        local_13 = true;
    }
    bool _e21 = local_13;
    if (_e21) {
        return 0.0;
    }
    float from_x = clamp(sqrt(max(((r - b_6.y) * (r + b_6.y)), 0.0)), a_6.x, b_6.x);
    float to_x = clamp(sqrt(max(((r - a_6.y) * (r + a_6.y)), 0.0)), a_6.x, b_6.x);
    float y_from = sqrt(max(((r - from_x) * (r + from_x)), 0.0));
    float y_to = sqrt(max(((r - to_x) * (r + to_x)), 0.0));
    float chord_1 = length(float2((to_x - from_x), (y_to - y_from)));
    float angle_1 = (2.0 * asin(min((chord_1 / (2.0 * r)), 1.0)));
    float square = (angle_1 * angle_1);
    float segment = (((((0.5 * r) * r) * angle_1) * square) * ((0.16666667 - (square / 120.0)) + ((square * square) / 5040.0)));
    float between = (((to_x - from_x) * (b_6.y - (0.5 * (y_from + y_to)))) - segment);
    return (max(between, 0.0) + ((b_6.x - to_x) * (b_6.y - a_6.y)));
}

float overlap(float p_4, float width, float lo_1, float hi_1)
{
    float half_ = (width * 0.5);
    return (max((min((p_4 + half_), hi_1) - max((p_4 - half_), lo_1)), 0.0) / width);
}

float shape_coverage(Shape s_4, float2 p_5, float4 m_1)
{
    bool local_14 = (bool)0;
    float limit = 1.0;
    bool local_15 = (bool)0;
    bool local_16 = (bool)0;
    bool local_17 = (bool)0;
    bool local_18 = (bool)0;
    bool local_19 = (bool)0;
    bool local_20 = (bool)0;
    bool local_21 = (bool)0;
    bool local_22 = (bool)0;
    bool local_23 = (bool)0;
    bool local_24 = (bool)0;
    bool local_25 = (bool)0;
    float cut = 0.0;
    int i_4 = int(0);

    if ((s_4.rect.z > 0.0)) {
        local_14 = (s_4.rect.w > 0.0);
    } else {
        local_14 = false;
    }
    bool _e14 = local_14;
    if (!(_e14)) {
        return 0.0;
    }
    if ((m_1.y == 0.0)) {
        local_15 = (m_1.z == 0.0);
    } else {
        local_15 = false;
    }
    bool _e28 = local_15;
    if (_e28) {
        const float _e39 = overlap(p_5.x, abs(m_1.x), s_4.rect.x, (s_4.rect.x + s_4.rect.z));
        const float _e50 = overlap(p_5.y, abs(m_1.w), s_4.rect.y, (s_4.rect.y + s_4.rect.w));
        limit = (_e39 * _e50);
        float _e52 = limit;
        if (!((_e52 == 0.0))) {
            const bool _e58 = is_rect(s_4);
            local_16 = _e58;
        } else {
            local_16 = true;
        }
        bool _e60 = local_16;
        if (_e60) {
            float _e61 = limit;
            return _e61;
        }
        const Corner _e62 = corner_of(s_4, p_5);
        if ((_e62.i < int(0))) {
            if ((s_4.smoothness == 0.0)) {
                local_18 = all((s_4.rx == s_4.ry));
            } else {
                local_18 = false;
            }
            bool _e78 = local_18;
            local_17 = !(_e78);
        } else {
            local_17 = false;
        }
        bool _e81 = local_17;
        if (_e81) {
            float _e82 = limit;
            return _e82;
        }
        float radius = s_4.rx[min(uint(max(_e62.i, int(0))), 3u)];
        float hx = (_e62.x + (abs(m_1.x) * 0.5));
        float hy = (_e62.y + (abs(m_1.w) * 0.5));
        if ((_e62.i >= int(0))) {
            local_19 = (radius == s_4.ry[min(uint(max(_e62.i, int(0))), 3u)]);
        } else {
            local_19 = false;
        }
        bool _e112 = local_19;
        if (_e112) {
            local_20 = (_e39 == 1.0);
        } else {
            local_20 = false;
        }
        bool _e118 = local_20;
        if (_e118) {
            local_21 = (_e50 == 1.0);
        } else {
            local_21 = false;
        }
        bool _e124 = local_21;
        if (_e124) {
            local_22 = (((hx * hx) + (hy * hy)) < (radius * radius));
        } else {
            local_22 = false;
        }
        bool _e133 = local_22;
        if (_e133) {
            return 1.0;
        }
    }
    if ((m_1.y == 0.0)) {
        local_23 = (m_1.z == 0.0);
    } else {
        local_23 = false;
    }
    bool _e144 = local_23;
    if (_e144) {
        local_24 = (s_4.smoothness == 0.0);
    } else {
        local_24 = false;
    }
    bool _e151 = local_24;
    if (_e151) {
        local_25 = all((s_4.rx == s_4.ry));
    } else {
        local_25 = false;
    }
    bool _e159 = local_25;
    if (_e159) {
        float2 half_1 = (0.5 * float2(abs(m_1.x), abs(m_1.w)));
        bool loop_init_1 = true;
        [loop] while(true) {
            if (!loop_init_1) {
                int _e200 = i_4;
                i_4 = asint(asuint(_e200) + asuint(int(1)));
            }
            loop_init_1 = false;
            int _e171 = i_4;
            if ((_e171 < int(4))) {
            } else {
                break;
            }
            {
                int _e175 = i_4;
                float r_4 = s_4.rx[min(uint(_e175), 3u)];
                if ((r_4 > 0.0)) {
                    int _e179 = i_4;
                    const float2 _e180 = corner_sign(_e179);
                    float2 center_ = (s_4.rect.xy + ((_e180 > (0.0).xx) ? (s_4.rect.zw - (r_4).xx) : (r_4).xx));
                    float2 at_5 = ((p_5 - center_) * _e180);
                    float _e195 = cut;
                    const float _e198 = corner_cut((at_5 - half_1), (at_5 + half_1), r_4);
                    cut = (_e195 + _e198);
                }
            }
        }
        float _e203 = limit;
        float _e204 = cut;
        return clamp((_e203 - (_e204 / ((4.0 * half_1.x) * half_1.y))), 0.0, 1.0);
    }
    const Edge _e215 = shape_edge(s_4, p_5);
    const float _e216 = edge_coverage(_e215, m_1);
    float _e217 = limit;
    return min(_e216, _e217);
}

Shape ConstructShape(float4 arg0, float4 arg1, float4 arg2, float arg3) {
    Shape ret = (Shape)0;
    ret.rect = arg0;
    ret.rx = arg1;
    ret.ry = arg2;
    ret.smoothness = arg3;
    return ret;
}

Shape inner_shape(Shape s_5, float4 w)
{
    float4 rx = (float4)0;
    float4 ry = (float4)0;
    float scale = 1.0;

    float4 rect_2 = float4((s_5.rect.x + w.w), (s_5.rect.y + w.x), ((s_5.rect.z - w.w) - w.y), ((s_5.rect.w - w.x) - w.z));
    rx = max((s_5.rx - float4(w.w, w.y, w.y, w.w)), (0.0).xxxx);
    ry = max((s_5.ry - float4(w.x, w.x, w.z, w.z)), (0.0).xxxx);
    float _e48 = rx.x;
    float _e50 = rx.y;
    if (((_e48 + _e50) > 0.0)) {
        float _e54 = scale;
        float _e57 = rx.x;
        float _e59 = rx.y;
        scale = min(_e54, (rect_2.z / (_e57 + _e59)));
    }
    float _e64 = rx.z;
    float _e66 = rx.w;
    if (((_e64 + _e66) > 0.0)) {
        float _e70 = scale;
        float _e73 = rx.z;
        float _e75 = rx.w;
        scale = min(_e70, (rect_2.z / (_e73 + _e75)));
    }
    float _e80 = ry.x;
    float _e82 = ry.w;
    if (((_e80 + _e82) > 0.0)) {
        float _e86 = scale;
        float _e89 = ry.x;
        float _e91 = ry.w;
        scale = min(_e86, (rect_2.w / (_e89 + _e91)));
    }
    float _e96 = ry.y;
    float _e98 = ry.z;
    if (((_e96 + _e98) > 0.0)) {
        float _e102 = scale;
        float _e105 = ry.y;
        float _e107 = ry.z;
        scale = min(_e102, (rect_2.w / (_e105 + _e107)));
    }
    float _e111 = scale;
    scale = max(_e111, 0.0);
    float4 _e114 = rx;
    float _e115 = scale;
    rx = (_e114 * _e115);
    float4 _e117 = ry;
    float _e118 = scale;
    ry = (_e117 * _e118);
    float4 _e120 = rx;
    float4 _e121 = ry;
    const Shape shape_1 = ConstructShape(rect_2, _e120, _e121, s_5.smoothness);
    return shape_1;
}

bool same_shape(Shape a_2, Shape b_1)
{
    bool local_26 = (bool)0;
    bool local_27 = (bool)0;
    bool local_28 = (bool)0;

    if (all((a_2.rect == b_1.rect))) {
        local_26 = all((a_2.rx == b_1.rx));
    } else {
        local_26 = false;
    }
    bool _e13 = local_26;
    if (_e13) {
        local_27 = all((a_2.ry == b_1.ry));
    } else {
        local_27 = false;
    }
    bool _e21 = local_27;
    if (_e21) {
        local_28 = (a_2.smoothness == b_1.smoothness);
    } else {
        local_28 = false;
    }
    bool _e28 = local_28;
    return _e28;
}

bool contains_shape(Shape a_3, Shape b_2)
{
    bool local_29 = (bool)0;
    bool local_30 = (bool)0;
    bool local_31 = (bool)0;

    const bool _e2 = same_shape(a_3, b_2);
    if (!(_e2)) {
        const bool _e6 = is_rect(a_3);
        if (_e6) {
            local_30 = all((a_3.rect.xy <= b_2.rect.xy));
        } else {
            local_30 = false;
        }
        bool _e16 = local_30;
        if (_e16) {
            local_31 = all(((a_3.rect.xy + a_3.rect.zw) >= (b_2.rect.xy + b_2.rect.zw)));
        } else {
            local_31 = false;
        }
        bool _e32 = local_31;
        local_29 = _e32;
    } else {
        local_29 = true;
    }
    bool _e34 = local_29;
    return _e34;
}

int2 naga_f2i32(float2 value) {
    return int2(clamp(value, -2147483600.0, 2147483500.0));
}

float clip_coverage(uint head_index, float2 p_6, Shape drawn, bool has_drawn)
{
    float factor = 1.0;
    Shape held = (Shape)0;
    bool holding = (bool)0;
    uint i_5 = (uint)0;
    int n = int(0);
    Shape own = (Shape)0;
    Shape limits = (Shape)0;
    Shape edge_1 = (Shape)0;
    bool has_edge = (bool)0;
    bool local_32 = (bool)0;
    bool local_33 = (bool)0;
    int relation = (int)0;
    bool local_34 = (bool)0;
    float2 areas = (float2)0;
    int k_2 = (int)0;
    Shape shape = (Shape)0;
    bool local_35 = (bool)0;
    bool needed = (bool)0;
    float c_1 = (float)0;
    bool local_36 = (bool)0;
    bool local_37 = (bool)0;
    bool local_38 = (bool)0;
    bool local_39 = (bool)0;
    float share = (float)0;
    bool local_40 = (bool)0;
    bool local_41 = (bool)0;

    held = drawn;
    holding = has_drawn;
    i_5 = head_index;
    bool loop_init_2 = true;
    [loop] while(true) {
        if (!loop_init_2) {
            int _e290 = n;
            n = asint(asuint(_e290) + asuint(int(1)));
        }
        loop_init_2 = false;
        int _e11 = n;
        if ((_e11 < int(16))) {
        } else {
            break;
        }
        {
            uint _e14 = i_5;
            if ((_e14 == NONE)) {
                break;
            }
            uint _e17 = i_5;
            const float4 _e18 = data(_e17);
            uint kind_3 = naga_f2u32(_e18.x);
            bool bounded = (_e18.z != 0.0);
            own = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if ((kind_3 == 1u)) {
                uint _e35 = i_5;
                const float4 _e38 = data((_e35 + 1u));
                uint _e39 = i_5;
                const float4 _e42 = data((_e39 + 2u));
                uint _e43 = i_5;
                const float4 _e46 = data((_e43 + 3u));
                own = ConstructShape(_e38, _e42, _e46, _e18.w);
            }
            limits = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if (bounded) {
                uint _e59 = i_5;
                const float4 _e62 = data((_e59 + 4u));
                limits.rect = _e62;
            }
            Shape _e63 = own;
            edge_1 = _e63;
            has_edge = false;
            if ((kind_3 == 1u)) {
                if (!(!(bounded))) {
                    Shape _e73 = limits;
                    Shape _e74 = own;
                    const bool _e75 = contains_shape(_e73, _e74);
                    local_32 = _e75;
                } else {
                    local_32 = true;
                }
                bool _e77 = local_32;
                has_edge = _e77;
            } else {
                if ((kind_3 == 0u)) {
                    local_33 = bounded;
                } else {
                    local_33 = false;
                }
                bool _e83 = local_33;
                if (_e83) {
                    Shape _e84 = limits;
                    edge_1 = _e84;
                    has_edge = true;
                }
            }
            relation = int(0);
            bool _e88 = holding;
            if (_e88) {
                bool _e91 = has_edge;
                local_34 = _e91;
            } else {
                local_34 = false;
            }
            bool _e93 = local_34;
            if (_e93) {
                Shape _e94 = edge_1;
                Shape _e95 = held;
                const bool _e96 = contains_shape(_e94, _e95);
                if (_e96) {
                    relation = int(1);
                } else {
                    Shape _e98 = held;
                    Shape _e99 = edge_1;
                    const bool _e100 = contains_shape(_e98, _e99);
                    if (_e100) {
                        relation = int(2);
                    } else {
                        relation = int(3);
                    }
                }
            }
            areas = (1.0).xx;
            k_2 = int(0);
            bool loop_init_3 = true;
            [loop] while(true) {
                if (!loop_init_3) {
                    int _e159 = k_2;
                    k_2 = asint(asuint(_e159) + asuint(int(1)));
                }
                loop_init_3 = false;
                int _e108 = k_2;
                if ((_e108 < int(2))) {
                } else {
                    break;
                }
                {
                    Shape _e111 = own;
                    shape = _e111;
                    if ((kind_3 == 1u)) {
                        int _e117 = relation;
                        local_35 = (_e117 != int(1));
                    } else {
                        local_35 = false;
                    }
                    bool _e121 = local_35;
                    needed = _e121;
                    int _e123 = k_2;
                    if ((_e123 == int(1))) {
                        Shape _e126 = held;
                        shape = _e126;
                        int _e127 = relation;
                        needed = (_e127 >= int(2));
                    }
                    bool _e130 = needed;
                    if (_e130) {
                        float4 _e132 = shape.rect;
                        float4 _e138 = shape.rx;
                        float4 _e140 = shape.ry;
                        float _e142 = shape.smoothness;
                        Shape at_6 = ConstructShape(float4(0.0, 0.0, _e132.zw), _e138, _e140, _e142);
                        float4 _e145 = shape.rect;
                        const float _e153 = shape_coverage(at_6, (p_6 - _e145.xy), float4(1.0, 0.0, 0.0, 1.0));
                        int _e154 = k_2;
                        if ((_e154 == int(0))) {
                            areas.x = _e153;
                        } else {
                            areas.y = _e153;
                        }
                    }
                }
            }
            int _e162 = relation;
            if ((_e162 != int(1))) {
                float _e166 = areas.x;
                c_1 = _e166;
                if ((kind_3 == 2u)) {
                    uint _e170 = i_5;
                    const float4 _e173 = data((_e170 + 1u));
                    float2 q_4 = floor(p_6);
                    c_1 = 0.0;
                    if ((q_4.x >= _e173.x)) {
                        local_36 = (q_4.y >= _e173.y);
                    } else {
                        local_36 = false;
                    }
                    bool _e185 = local_36;
                    if (_e185) {
                        local_37 = (q_4.x < _e173.z);
                    } else {
                        local_37 = false;
                    }
                    bool _e192 = local_37;
                    if (_e192) {
                        local_38 = (q_4.y < _e173.w);
                    } else {
                        local_38 = false;
                    }
                    bool _e199 = local_38;
                    if (_e199) {
                        uint _e200 = i_5;
                        const float4 _e203 = data((_e200 + 2u));
                        int2 uv_2 = naga_f2i32((q_4 + _e203.xy));
                        float4 _e209 = mask_atlas.Load(int3(uv_2, int(0)));
                        c_1 = _e209.x;
                    }
                } else {
                    if ((kind_3 == 3u)) {
                        c_1 = 0.0;
                    }
                }
                if (bounded) {
                    float4 b_7 = limits.rect;
                    const float _e222 = overlap((p_6.x - b_7.x), 1.0, 0.0, b_7.z);
                    const float _e229 = overlap((p_6.y - b_7.y), 1.0, 0.0, b_7.w);
                    float _e230 = c_1;
                    c_1 = min(_e230, (_e222 * _e229));
                }
                int _e233 = relation;
                if ((_e233 == int(0))) {
                    float _e236 = factor;
                    float _e237 = c_1;
                    factor = (_e236 * _e237);
                    bool _e239 = holding;
                    if (!(_e239)) {
                        bool _e243 = has_edge;
                        local_39 = _e243;
                    } else {
                        local_39 = false;
                    }
                    bool _e245 = local_39;
                    if (_e245) {
                        Shape _e246 = edge_1;
                        held = _e246;
                        holding = true;
                    }
                } else {
                    float a_7 = areas.y;
                    share = 0.0;
                    if ((a_7 > 0.0)) {
                        float _e254 = c_1;
                        share = min((_e254 / a_7), 1.0);
                        int _e258 = relation;
                        if ((_e258 == int(3))) {
                            local_40 = (a_7 < 1.0);
                        } else {
                            local_40 = false;
                        }
                        bool _e266 = local_40;
                        if (_e266) {
                            float _e269 = c_1;
                            local_41 = (_e269 < 1.0);
                        } else {
                            local_41 = false;
                        }
                        bool _e273 = local_41;
                        if (_e273) {
                            float _e274 = c_1;
                            share = (min(_e274, a_7) / a_7);
                        }
                    }
                    float _e277 = factor;
                    float _e278 = share;
                    factor = (_e277 * _e278);
                    int _e280 = relation;
                    if ((_e280 == int(2))) {
                        Shape _e283 = edge_1;
                        held = _e283;
                    } else {
                        holding = false;
                    }
                }
            }
            float _e285 = factor;
            if ((_e285 == 0.0)) {
                break;
            }
            const uint _e289 = index_of(_e18.y);
            i_5 = _e289;
        }
    }
    float _e293 = factor;
    return _e293;
}

int naga_mod(int lhs, int rhs) {
    int divisor = ((lhs == int(-2147483647 - 1) & rhs == -1) | (rhs == 0)) ? 1 : rhs;
    return lhs - (lhs / divisor) * divisor;
}

int naga_f2i32(float value) {
    return int(clamp(value, -2147483600.0, 2147483500.0));
}

int image_texel(int i_6, float lo_2, float hi_2, int len, uint extend)
{
    int k_3 = (int)0;
    int k_4 = (int)0;

    int low = naga_f2i32(max(floor(lo_2), 0.0));
    int high = max(asint(asuint(min(naga_f2i32(ceil(hi_2)), len)) - asuint(int(1))), low);
    int count_5 = asint(asuint(asint(asuint(high) - asuint(low))) + asuint(int(1)));
    if ((extend == 1u)) {
        k_3 = naga_mod(asint(asuint(i_6) - asuint(low)), count_5);
        int _e23 = k_3;
        if ((_e23 < int(0))) {
            int _e26 = k_3;
            k_3 = asint(asuint(_e26) + asuint(count_5));
        }
        int _e28 = k_3;
        return asint(asuint(_e28) + asuint(low));
    }
    if ((extend == 2u)) {
        k_4 = naga_mod(asint(asuint(i_6) - asuint(low)), asint(asuint(int(2)) * asuint(count_5)));
        int _e37 = k_4;
        if ((_e37 < int(0))) {
            int _e40 = k_4;
            k_4 = asint(asuint(_e40) + asuint(asint(asuint(int(2)) * asuint(count_5))));
        }
        int _e44 = k_4;
        int _e47 = k_4;
        return asint(asuint(low) + asuint(min(_e44, asint(asuint(asint(asuint(asint(asuint(int(2)) * asuint(count_5))) - asuint(_e47))) - asuint(int(1))))));
    }
    return clamp(i_6, low, high);
}

int naga_div(int lhs, int rhs) {
    return lhs / (((lhs == int(-2147483647 - 1) & rhs == -1) | (rhs == 0)) ? 1 : rhs);
}

Level ConstructLevel(int2 arg0, int2 arg1, float4 arg2) {
    Level ret = (Level)0;
    ret.origin = arg0;
    ret.size = arg1;
    ret.source = arg2;
    return ret;
}

Level image_level(int2 at, int2 size, float4 source, uint level)
{
    int2 origin = int2(int(0), int(0));
    int2 s_6 = (int2)0;
    int y_1 = int(0);
    uint k_5 = 1u;

    s_6 = size;
    bool loop_init_4 = true;
    [loop] while(true) {
        if (!loop_init_4) {
            uint _e35 = k_5;
            k_5 = (_e35 + 1u);
        }
        loop_init_4 = false;
        uint _e13 = k_5;
        if ((_e13 <= level)) {
        } else {
            break;
        }
        {
            int _e16 = s_6.x;
            int _e22 = s_6.y;
            s_6 = int2(naga_div(asint(asuint(_e16) + asuint(int(1))), int(2)), naga_div(asint(asuint(_e22) + asuint(int(1))), int(2)));
            int _e29 = y_1;
            origin = int2(size.x, _e29);
            int _e31 = y_1;
            int _e33 = s_6.y;
            y_1 = asint(asuint(_e31) + asuint(_e33));
        }
    }
    float factor_1 = float((1u << level));
    int2 _e41 = origin;
    int2 _e43 = s_6;
    const Level level_1 = ConstructLevel(asint(asuint(at) + asuint(_e41)), _e43, (source / (factor_1).xxxx));
    return level_1;
}

float4 image_fetch(Level l, int x_1, int y_2, uint2 extend_1)
{
    const int _e11 = image_texel(x_1, l.source.x, l.source.z, l.size.x, extend_1.x);
    const int _e19 = image_texel(y_2, l.source.y, l.source.w, l.size.y, extend_1.y);
    float4 _e25 = image_tex.Load(int3(asint(asuint(l.origin) + asuint(int2(_e11, _e19))), int(0)));
    return _e25;
}

float4 image_bilinear(Level l_1, float2 p_7, uint2 extend_2)
{
    float2 q_5 = (p_7 - (0.5).xx);
    float2 f_1 = floor(q_5);
    float2 uv_3 = (q_5 - f_1);
    int2 i_14 = naga_f2i32(clamp(f_1, (-100000000.0).xx, (100000000.0).xx));
    const float4 _e16 = image_fetch(l_1, i_14.x, i_14.y, extend_2);
    const float4 _e21 = image_fetch(l_1, asint(asuint(i_14.x) + asuint(int(1))), i_14.y, extend_2);
    const float4 _e26 = image_fetch(l_1, i_14.x, asint(asuint(i_14.y) + asuint(int(1))), extend_2);
    const float4 _e33 = image_fetch(l_1, asint(asuint(i_14.x) + asuint(int(1))), asint(asuint(i_14.y) + asuint(int(1))), extend_2);
    float4 top = (_e16 + ((_e21 - _e16) * uv_3.x));
    float4 bottom_1 = (_e26 + ((_e33 - _e26) * uv_3.x));
    return (top + ((bottom_1 - top) * uv_3.y));
}

uint4 image_sample(Sample r_1)
{
    float2 p_13 = r_1.p;
    int2 size_1 = r_1.size;
    float4 source_1 = r_1.source;
    uint2 extend_4 = r_1.extend;
    if (r_1.nearest) {
        const Level _e8 = image_level(r_1.offset, size_1, source_1, 0u);
        int2 i_15 = naga_f2i32(clamp(floor(p_13), (-100000000.0).xx, (100000000.0).xx));
        const float4 _e18 = image_fetch(_e8, i_15.x, i_15.y, extend_4);
        const uint4 _e19 = bytes(_e18);
        return _e19;
    }
    float level_2 = min(r_1.lod, float(r_1.levels));
    uint low_1 = naga_f2u32(level_2);
    float fraction = (level_2 - float(low_1));
    const Level _e28 = image_level(r_1.offset, size_1, source_1, low_1);
    const float4 _e34 = image_bilinear(_e28, (p_13 / (float((1u << low_1))).xx), extend_4);
    if ((fraction == 0.0)) {
        const uint4 _e37 = pack_premul(_e34);
        return _e37;
    }
    const Level _e41 = image_level(r_1.offset, size_1, source_1, (low_1 + 1u));
    const float4 _e47 = image_bilinear(_e41, (p_13 / (float((2u << low_1))).xx), extend_4);
    const uint4 _e51 = pack_premul((_e34 + ((_e47 - _e34) * fraction)));
    return _e51;
}

float bayer(int x_2, int y_3)
{
    uint v_5 = 0u;
    uint i_7 = 0u;

    uint ux = uint((x_2 & int(7)));
    uint uy = uint((y_3 & int(7)));
    uint xy = (ux ^ uy);
    bool loop_init_5 = true;
    [loop] while(true) {
        if (!loop_init_5) {
            uint _e40 = i_7;
            i_7 = (_e40 + 1u);
        }
        loop_init_5 = false;
        uint _e13 = i_7;
        if ((_e13 < 3u)) {
        } else {
            break;
        }
        {
            uint _e16 = v_5;
            uint _e17 = i_7;
            uint _e23 = i_7;
            v_5 = (_e16 | (((xy >> _e17) & 1u) << (5u - (2u * _e23))));
            uint _e28 = v_5;
            uint _e29 = i_7;
            uint _e35 = i_7;
            v_5 = (_e28 | (((ux >> _e29) & 1u) << (4u - (2u * _e35))));
        }
    }
    uint _e43 = v_5;
    return ((float(_e43) + 0.5) / 64.0);
}

uint3 naga_f2u32(float3 value) {
    return uint3(clamp(value, 0.0, 4294967000.0));
}

uint4 quantize_dithered(float4 v_6, int x_3, int y_4)
{
    const float _e3 = bayer(x_3, y_4);
    const uint _e5 = byte(v_6.w);
    uint3 c_7 = naga_f2u32(((clamp(v_6.xyz, (0.0).xxx, (1.0).xxx) * 255.0) + (_e3).xxx));
    return uint4(min(c_7.x, _e5), min(c_7.y, _e5), min(c_7.z, _e5), _e5);
}

float cbrt(float v_7)
{
    return (float(sign(v_7)) * pow(abs(v_7), 0.33333334));
}

float to_linear1_(float c_2)
{
    float a_8 = abs(c_2);
    if ((a_8 <= 0.04045)) {
        return (c_2 / 12.92);
    }
    return (float(sign(c_2)) * pow(((a_8 + 0.055) / 1.055), 2.4));
}

float to_srgb1_(float c_3)
{
    float a_9 = abs(c_3);
    if ((a_9 <= 0.0031308)) {
        return (c_3 * 12.92);
    }
    return (float(sign(c_3)) * ((1.055 * pow(a_9, 0.41666666)) - 0.055));
}

float3 to_oklch(float3 c_4)
{
    float h = (float)0;

    const float _e2 = to_linear1_(c_4.x);
    const float _e4 = to_linear1_(c_4.y);
    const float _e6 = to_linear1_(c_4.z);
    const float _e15 = cbrt((((0.41222146 * _e2) + (0.53633255 * _e4)) + (0.051445995 * _e6)));
    const float _e24 = cbrt((((0.2119035 * _e2) + (0.6806995 * _e4)) + (0.10739696 * _e6)));
    const float _e33 = cbrt((((0.08830246 * _e2) + (0.28171885 * _e4)) + (0.6299787 * _e6)));
    float l_4 = (((0.21045426 * _e15) + (0.7936178 * _e24)) - (0.004072047 * _e33));
    float a_10 = (((1.9779985 * _e15) - (2.4285922 * _e24)) + (0.4505937 * _e33));
    float bb = (((0.025904037 * _e15) + (0.78277177 * _e24)) - (0.80867577 * _e33));
    float chroma = length(float2(a_10, bb));
    if ((chroma < 1e-6)) {
        return float3(l_4, 0.0, 0.0);
    }
    h = (atan2(bb, a_10) * 57.295776);
    float _e69 = h;
    if ((_e69 < 0.0)) {
        float _e72 = h;
        h = (_e72 + 360.0);
    }
    float _e75 = h;
    return float3(l_4, chroma, _e75);
}

float3 from_oklch(float3 lch)
{
    float h_1 = (lch.z * 0.017453292);
    float a_11 = (lch.y * cos(h_1));
    float b_8 = (lch.y * sin(h_1));
    float l_5 = ((lch.x + (0.39633778 * a_11)) + (0.21580376 * b_8));
    float m_5 = ((lch.x - (0.105561346 * a_11)) - (0.06385417 * b_8));
    float s_10 = ((lch.x - (0.08948418 * a_11)) - (1.2914855 * b_8));
    float l3_ = ((l_5 * l_5) * l_5);
    float m3_ = ((m_5 * m_5) * m_5);
    float s3_ = ((s_10 * s_10) * s_10);
    const float _e45 = to_srgb1_((((4.0767417 * l3_) - (3.3077116 * m3_)) + (0.23096994 * s3_)));
    const float _e54 = to_srgb1_((((-1.268438 * l3_) + (2.6097574 * m3_)) - (0.34131938 * s3_)));
    const float _e63 = to_srgb1_((((-0.0041960864 * l3_) - (0.7034186 * m3_)) + (1.7076147 * s3_)));
    return float3(_e45, _e54, _e63);
}

float naga_mod(float lhs, float rhs) {
    return lhs - rhs * trunc(lhs / rhs);
}

float4 mix_oklch(float4 a_4, float4 b_3, float u)
{
    float3 p_8 = (float3)0;
    float3 q = (float3)0;
    bool local_42 = (bool)0;
    bool local_43 = (bool)0;
    float delta = (float)0;

    float wa = (a_4.w * (1.0 - u));
    float wb = (b_3.w * u);
    float sum_2 = (wa + wb);
    if ((sum_2 == 0.0)) {
        return (0.0).xxxx;
    }
    float left_1 = (wa / sum_2);
    float right_1 = (wb / sum_2);
    const float3 _e17 = to_oklch(a_4.xyz);
    p_8 = _e17;
    const float3 _e20 = to_oklch(b_3.xyz);
    q = _e20;
    float _e23 = p_8.y;
    if (!((_e23 == 0.0))) {
        local_42 = (left_1 == 0.0);
    } else {
        local_42 = true;
    }
    bool _e32 = local_42;
    if (_e32) {
        float _e35 = q.z;
        p_8.z = _e35;
    }
    float _e37 = q.y;
    if (!((_e37 == 0.0))) {
        local_43 = (right_1 == 0.0);
    } else {
        local_43 = true;
    }
    bool _e46 = local_43;
    if (_e46) {
        float _e49 = p_8.z;
        q.z = _e49;
    }
    float _e51 = q.z;
    float _e53 = p_8.z;
    delta = naga_mod(((_e51 - _e53) + 180.0), 360.0);
    float _e60 = delta;
    if ((_e60 < 0.0)) {
        float _e63 = delta;
        delta = (_e63 + 360.0);
    }
    float _e66 = delta;
    delta = (_e66 - 180.0);
    float _e70 = p_8.x;
    float _e73 = q.x;
    float _e77 = p_8.y;
    float _e80 = q.y;
    float _e84 = p_8.z;
    float _e85 = delta;
    const float3 _e89 = from_oklch(float3(((_e70 * left_1) + (_e73 * right_1)), ((_e77 * left_1) + (_e80 * right_1)), (_e84 + (_e85 * u))));
    return float4((clamp(_e89, (0.0).xxx, (1.0).xxx) * sum_2), sum_2);
}

float euclid(float v_8, float m_2)
{
    bool local_44 = (bool)0;
    bool local_45 = (bool)0;

    if (!(!((m_2 > 0.0)))) {
        local_44 = !(((v_8 - v_8) == 0.0));
    } else {
        local_44 = true;
    }
    bool _e13 = local_44;
    if (_e13) {
        return 0.0;
    }
    float q_6 = floor((v_8 / m_2));
    if (!(((q_6 - q_6) == 0.0))) {
        return 0.0;
    }
    float r_5 = (v_8 - (m_2 * q_6));
    if (!((r_5 >= m_2))) {
        local_45 = (r_5 < 0.0);
    } else {
        local_45 = true;
    }
    bool _e31 = local_45;
    return (_e31 ? 0.0 : r_5);
}

GradSample ConstructGradSample(float4 arg0, uint4 arg1, bool arg2) {
    GradSample ret = (GradSample)0;
    ret.value = arg0;
    ret.exact = arg1;
    ret.is_exact = arg2;
    return ret;
}

GradSample eval_gradient_stops(uint at_1, float t_3, uint space, uint count)
{
    uint hi_3 = 0u;
    uint i_8 = 0u;
    bool local_46 = (bool)0;
    float4 value = (float4)0;

    bool loop_init_6 = true;
    [loop] while(true) {
        if (!loop_init_6) {
            uint _e22 = i_8;
            i_8 = (_e22 + 1u);
        }
        loop_init_6 = false;
        uint _e8 = i_8;
        if ((_e8 < count)) {
        } else {
            break;
        }
        {
            uint _e10 = i_8;
            const float4 _e16 = data(((at_1 + (_e10 * 3u)) + 2u));
            if ((_e16.x <= t_3)) {
                uint _e19 = i_8;
                hi_3 = (_e19 + 1u);
            } else {
                break;
            }
        }
    }
    uint _e25 = hi_3;
    if ((_e25 == 0u)) {
        const float4 _e30 = data((at_1 + 1u));
        const uint4 _e31 = bytes(_e30);
        const GradSample gradsample = ConstructGradSample(_e30, _e31, true);
        return gradsample;
    }
    uint _e34 = hi_3;
    if ((_e34 == count)) {
        const float4 _e43 = data(((at_1 + ((count - 1u) * 3u)) + 1u));
        const uint4 _e44 = bytes(_e43);
        const GradSample gradsample_1 = ConstructGradSample(_e43, _e44, true);
        return gradsample_1;
    }
    uint _e47 = hi_3;
    uint a_at = (at_1 + ((_e47 - 1u) * 3u));
    uint _e53 = hi_3;
    uint b_at = (at_1 + (_e53 * 3u));
    const float4 _e59 = data((a_at + 2u));
    float oa = _e59.x;
    const float4 _e63 = data((b_at + 2u));
    float ob = _e63.x;
    float delta_1 = (ob - oa);
    if (!((delta_1 > 0.0))) {
        const float4 _e71 = data((a_at + 1u));
        const uint4 _e72 = bytes(_e71);
        const GradSample gradsample_2 = ConstructGradSample(_e71, _e72, true);
        return gradsample_2;
    }
    float u_3 = ((t_3 - oa) / delta_1);
    const float4 _e77 = data(a_at);
    const float4 _e78 = data(b_at);
    if (!((u_3 == 0.0))) {
        local_46 = all((_e77 == _e78));
    } else {
        local_46 = true;
    }
    bool _e87 = local_46;
    if (_e87) {
        const float4 _e90 = data((a_at + 1u));
        const uint4 _e91 = bytes(_e90);
        const GradSample gradsample_3 = ConstructGradSample(_e90, _e91, true);
        return gradsample_3;
    }
    if ((space == 0u)) {
        float4 pa = float4((clamp(_e77.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e77.w, 0.0, 1.0)), clamp(_e77.w, 0.0, 1.0));
        float4 pb = float4((clamp(_e78.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e78.w, 0.0, 1.0)), clamp(_e78.w, 0.0, 1.0));
        value = (pa + ((pb - pa) * u_3));
    } else {
        const float4 _e132 = mix_oklch(_e77, _e78, u_3);
        value = _e132;
    }
    float4 _e133 = value;
    const GradSample gradsample_4 = ConstructGradSample(_e133, (0u).xxxx, false);
    return gradsample_4;
}

float4 premul_stop(float4 c_5)
{
    float a_12 = clamp(c_5.w, 0.0, 1.0);
    return float4((clamp(c_5.xyz, (0.0).xxx, (1.0).xxx) * a_12), a_12);
}

uint4 gradient_color(uint at_2, float t_in, uint extend_3, uint space_1, uint count_1, float2 dt, int x_4, int y_5)
{
    bool local_47 = (bool)0;
    float4 sum = (0.0).xxxx;
    uint i_9 = 0u;
    bool local_48 = (bool)0;
    float phase = (float)0;
    bool local_49 = (bool)0;
    uint hi_4 = 0u;
    uint i_10 = 0u;
    uint l_2 = (uint)0;
    bool local_50 = (bool)0;
    bool local_51 = (bool)0;
    uint r_2 = (uint)0;
    bool local_52 = (bool)0;
    bool local_53 = (bool)0;

    if ((count_1 == 0u)) {
        return (0u).xxxx;
    }
    const float4 _e19 = data(((at_2 + ((count_1 - 1u) * 3u)) + 1u));
    if (!(((t_in - t_in) == 0.0))) {
        const uint4 _e24 = bytes(_e19);
        return _e24;
    }
    if ((extend_3 == 0u)) {
        const GradSample _e27 = eval_gradient_stops(at_2, t_in, space_1, count_1);
        if (_e27.is_exact) {
            return _e27.exact;
        }
        const uint4 _e31 = quantize_dithered(_e27.value, x_4, y_5);
        return _e31;
    }
    const float4 _e34 = data((at_2 + 2u));
    float first_1 = _e34.x;
    const float4 _e43 = data(((at_2 + ((count_1 - 1u) * 3u)) + 2u));
    float last = _e43.x;
    float period = (last - first_1);
    if (!(!((period > 0.0)))) {
        local_47 = !(((period - period) == 0.0));
    } else {
        local_47 = true;
    }
    bool _e57 = local_47;
    if (_e57) {
        const uint4 _e58 = bytes(_e19);
        return _e58;
    }
    float dx_1 = abs(dt.x);
    float dy_2 = abs(dt.y);
    float span = (0.5 * (dx_1 + dy_2));
    if (!(((span - span) == 0.0))) {
        const uint4 _e70 = bytes(_e19);
        return _e70;
    }
    if ((period <= (dx_1 + dy_2))) {
        bool loop_init_7 = true;
        [loop] while(true) {
            if (!loop_init_7) {
                uint _e132 = i_9;
                i_9 = (_e132 + 1u);
            }
            loop_init_7 = false;
            uint _e78 = i_9;
            if (((_e78 + 1u) < count_1)) {
            } else {
                break;
            }
            {
                uint _e82 = i_9;
                const float4 _e90 = data(((at_2 + ((_e82 + 1u) * 3u)) + 2u));
                uint _e92 = i_9;
                const float4 _e98 = data(((at_2 + (_e92 * 3u)) + 2u));
                float step_ = max((_e90.x - _e98.x), 0.0);
                if ((step_ > 0.0)) {
                    local_48 = ((step_ - step_) == 0.0);
                } else {
                    local_48 = false;
                }
                bool _e111 = local_48;
                if (_e111) {
                    uint _e112 = i_9;
                    const float4 _e116 = data((at_2 + (_e112 * 3u)));
                    const float4 _e117 = premul_stop(_e116);
                    uint _e118 = i_9;
                    const float4 _e124 = data((at_2 + ((_e118 + 1u) * 3u)));
                    const float4 _e125 = premul_stop(_e124);
                    float4 _e126 = sum;
                    sum = (_e126 + ((0.5 * (_e117 + _e125)) * step_));
                }
            }
        }
        float4 _e135 = sum;
        const uint4 _e138 = pack_premul((_e135 / (period).xxxx));
        return _e138;
    }
    if ((extend_3 == 1u)) {
        const float _e143 = euclid((t_in - first_1), period);
        phase = _e143;
    } else {
        const float _e147 = euclid((t_in - first_1), (2.0 * period));
        phase = min(_e147, ((2.0 * period) - _e147));
    }
    float _e152 = phase;
    float tw = (first_1 + _e152);
    const GradSample _e154 = eval_gradient_stops(at_2, tw, space_1, count_1);
    if ((span == 0.0)) {
        if (_e154.is_exact) {
            return _e154.exact;
        }
        const uint4 _e160 = quantize_dithered(_e154.value, x_4, y_5);
        return _e160;
    }
    const float4 _e161 = data(at_2);
    const float4 _e167 = data((at_2 + ((count_1 - 1u) * 3u)));
    if ((extend_3 == 1u)) {
        local_49 = any((_e161 != _e167));
    } else {
        local_49 = false;
    }
    bool _e175 = local_49;
    if (_e175) {
        float _e176 = phase;
        if ((_e176 < span)) {
            float _e178 = phase;
            const float _e180 = half_plane(-(_e178), dx_1, dy_2);
            const float4 _e181 = premul_stop(_e167);
            const uint4 _e184 = pack_premul(lerp(_e181, _e154.value, _e180));
            return _e184;
        }
        float _e185 = phase;
        if (((period - _e185) < span)) {
            float _e188 = phase;
            const float _e190 = half_plane((_e188 - period), dx_1, dy_2);
            const float4 _e191 = premul_stop(_e161);
            const uint4 _e194 = pack_premul(lerp(_e191, _e154.value, _e190));
            return _e194;
        }
    }
    bool loop_init_8 = true;
    [loop] while(true) {
        if (!loop_init_8) {
            uint _e213 = i_10;
            i_10 = (_e213 + 1u);
        }
        loop_init_8 = false;
        uint _e199 = i_10;
        if ((_e199 < count_1)) {
        } else {
            break;
        }
        {
            uint _e201 = i_10;
            const float4 _e207 = data(((at_2 + (_e201 * 3u)) + 2u));
            if ((_e207.x <= tw)) {
                uint _e210 = i_10;
                hi_4 = (_e210 + 1u);
            } else {
                break;
            }
        }
    }
    uint _e216 = hi_4;
    if ((_e216 >= 2u)) {
        uint _e219 = hi_4;
        l_2 = (_e219 - 1u);
        uint _e223 = l_2;
        const float4 _e229 = data(((at_2 + (_e223 * 3u)) + 2u));
        float edge_6 = _e229.x;
        if (((tw - edge_6) < span)) {
            [loop] while(true) {
                uint _e233 = l_2;
                if ((_e233 > 0u)) {
                    uint _e238 = l_2;
                    const float4 _e246 = data(((at_2 + ((_e238 - 1u) * 3u)) + 2u));
                    local_50 = (_e246.x == edge_6);
                } else {
                    local_50 = false;
                }
                bool _e250 = local_50;
                if (_e250) {
                } else {
                    break;
                }
                {
                    uint _e251 = l_2;
                    l_2 = (_e251 - 1u);
                }
            }
            uint _e254 = l_2;
            const float4 _e258 = data((at_2 + (_e254 * 3u)));
            uint _e259 = hi_4;
            const float4 _e265 = data((at_2 + ((_e259 - 1u) * 3u)));
            uint _e266 = l_2;
            uint _e267 = hi_4;
            if ((_e266 < (_e267 - 1u))) {
                local_51 = any((_e258 != _e265));
            } else {
                local_51 = false;
            }
            bool _e276 = local_51;
            if (_e276) {
                const float _e278 = half_plane((edge_6 - tw), dx_1, dy_2);
                const float4 _e279 = premul_stop(_e258);
                const uint4 _e282 = pack_premul(lerp(_e279, _e154.value, _e278));
                return _e282;
            }
        }
    }
    uint _e283 = hi_4;
    if (((_e283 + 1u) < count_1)) {
        uint _e287 = hi_4;
        const float4 _e293 = data(((at_2 + (_e287 * 3u)) + 2u));
        float edge_7 = _e293.x;
        if (((edge_7 - tw) < span)) {
            uint _e297 = hi_4;
            r_2 = _e297;
            [loop] while(true) {
                uint _e299 = r_2;
                if (((_e299 + 1u) < count_1)) {
                    uint _e305 = r_2;
                    const float4 _e313 = data(((at_2 + ((_e305 + 1u) * 3u)) + 2u));
                    local_52 = (_e313.x == edge_7);
                } else {
                    local_52 = false;
                }
                bool _e317 = local_52;
                if (_e317) {
                } else {
                    break;
                }
                {
                    uint _e318 = r_2;
                    r_2 = (_e318 + 1u);
                }
            }
            uint _e321 = hi_4;
            const float4 _e325 = data((at_2 + (_e321 * 3u)));
            uint _e326 = r_2;
            const float4 _e330 = data((at_2 + (_e326 * 3u)));
            uint _e331 = r_2;
            uint _e332 = hi_4;
            if ((_e331 > _e332)) {
                local_53 = any((_e325 != _e330));
            } else {
                local_53 = false;
            }
            bool _e339 = local_53;
            if (_e339) {
                const float _e341 = half_plane((tw - edge_7), dx_1, dy_2);
                const float4 _e342 = premul_stop(_e330);
                const uint4 _e345 = pack_premul(lerp(_e342, _e154.value, _e341));
                return _e345;
            }
        }
    }
    if (_e154.is_exact) {
        return _e154.exact;
    }
    const uint4 _e349 = quantize_dithered(_e154.value, x_4, y_5);
    return _e349;
}

uint4 paint_color(uint at_3, float2 p_9, float4 inline_color, bool use_direct, Sample direct)
{
    Sample request = (Sample)0;
    float t_4 = 1.0;
    float2 dt_1 = (0.0).xx;
    bool local_54 = (bool)0;
    bool local_55 = (bool)0;
    bool local_56 = (bool)0;
    bool local_57 = (bool)0;
    bool local_58 = (bool)0;
    float angle = (float)0;
    bool local_59 = (bool)0;
    bool local_60 = (bool)0;

    request = direct;
    if (!(use_direct)) {
        if ((at_3 == NONE)) {
            const uint4 _e9 = bytes(inline_color);
            return _e9;
        }
        const float4 _e10 = data(at_3);
        uint kind_4 = naga_f2u32(_e10.x);
        if ((kind_4 == 0u)) {
            const float4 _e17 = data((at_3 + 1u));
            const uint4 _e18 = bytes(_e17);
            return _e18;
        }
        const float4 _e21 = data((at_3 + 1u));
        const float4 _e24 = data((at_3 + 2u));
        const float4 _e27 = data((at_3 + 3u));
        float2 q_7 = float2((((_e24.x * p_9.x) + (_e24.z * p_9.y)) + _e27.x), (((_e24.y * p_9.x) + (_e24.w * p_9.y)) + _e27.y));
        if ((kind_4 != 4u)) {
            if ((kind_4 == 1u)) {
                float2 d_1 = (_e21.zw - _e21.xy);
                float len2_ = dot(d_1, d_1);
                if ((len2_ > 0.0)) {
                    t_4 = (dot((q_7 - _e21.xy), d_1) / len2_);
                    if ((naga_f2u32(_e10.y) != 0u)) {
                        dt_1 = (float2(dot(d_1, _e24.xy), dot(d_1, _e24.zw)) / (len2_).xx);
                    }
                }
            } else {
                if ((kind_4 == 2u)) {
                    float rx_5 = _e21.z;
                    float ry_5 = _e21.w;
                    if ((rx_5 > 0.0)) {
                        local_54 = (ry_5 > 0.0);
                    } else {
                        local_54 = false;
                    }
                    bool _e88 = local_54;
                    if (_e88) {
                        local_55 = ((rx_5 - rx_5) == 0.0);
                    } else {
                        local_55 = false;
                    }
                    bool _e95 = local_55;
                    if (_e95) {
                        local_56 = ((ry_5 - ry_5) == 0.0);
                    } else {
                        local_56 = false;
                    }
                    bool valid = local_56;
                    if (valid) {
                        float2 d_2 = (q_7 - _e21.xy);
                        if ((rx_5 == ry_5)) {
                            t_4 = (length(d_2) / rx_5);
                        } else {
                            t_4 = length((d_2 / float2(rx_5, ry_5)));
                        }
                        if ((naga_f2u32(_e10.y) != 0u)) {
                            float _e117 = t_4;
                            local_57 = (_e117 > 0.0);
                        } else {
                            local_57 = false;
                        }
                        bool _e121 = local_57;
                        if (_e121) {
                            float _e124 = t_4;
                            float _e125 = t_4;
                            local_58 = ((_e124 - _e125) == 0.0);
                        } else {
                            local_58 = false;
                        }
                        bool _e130 = local_58;
                        if (_e130) {
                            float2 u_4 = (d_2 / float2(rx_5, ry_5));
                            float _e133 = t_4;
                            float2 g = ((u_4 / (_e133).xx) / float2(rx_5, ry_5));
                            dt_1 = float2(dot(g, _e24.xy), dot(g, _e24.zw));
                        }
                    }
                } else {
                    float2 d_3 = (q_7 - _e21.xy);
                    angle = atan2(d_3.y, d_3.x);
                    if ((d_3.x == 0.0)) {
                        local_59 = (d_3.y == 0.0);
                    } else {
                        local_59 = false;
                    }
                    bool _e158 = local_59;
                    if (_e158) {
                        angle = 0.0;
                    }
                    float _e160 = angle;
                    const float _e164 = euclid((_e160 - _e21.z), TAU);
                    t_4 = (_e164 / TAU);
                    if ((naga_f2u32(_e10.y) != 0u)) {
                        float len2_1 = dot(d_3, d_3);
                        if ((len2_1 > 0.0)) {
                            local_60 = ((len2_1 - len2_1) == 0.0);
                        } else {
                            local_60 = false;
                        }
                        bool _e180 = local_60;
                        if (_e180) {
                            float scale_2 = (1.0 / (TAU * len2_1));
                            float2 g_1 = float2((-(d_3.y) * scale_2), (d_3.x * scale_2));
                            dt_1 = float2(dot(g_1, _e24.xy), dot(g_1, _e24.zw));
                        }
                    }
                }
            }
            int2 pixel = naga_f2i32(floor(p_9));
            float _e200 = t_4;
            float2 _e207 = dt_1;
            const uint4 _e210 = gradient_color((at_3 + 4u), _e200, naga_f2u32(_e10.y), naga_f2u32(_e10.z), naga_f2u32(_e10.w), _e207, pixel.x, pixel.y);
            return _e210;
        }
        request.p = q_7;
        request.size = naga_f2i32(_e21.xy);
        request.source = float4(0.0, 0.0, _e21.x, _e21.y);
        request.extend = uint2(naga_f2u32(_e21.z), naga_f2u32(_e21.w));
        request.nearest = (_e10.y == 0.0);
        request.lod = _e10.z;
        request.levels = naga_f2u32(_e10.w);
        request.offset = naga_f2i32(_e27.zw);
    }
    Sample _e239 = request;
    const uint4 _e240 = image_sample(_e239);
    return _e240;
}

Pixel ConstructPixel(float4 arg0, float4 arg1) {
    Pixel ret = (Pixel)0;
    ret.color = arg0;
    ret.mask = arg1;
    return ret;
}

Pixel solid_pixel(uint4 c_6)
{
    const float4 _e1 = to_unorm(c_6);
    const Pixel pixel_1 = ConstructPixel(_e1, (_e1.w).xxxx);
    return pixel_1;
}

float2 local_point(Varyings v_9, float2 device)
{
    float4 m_6 = v_9.m;
    return float2((((m_6.x * device.x) + (m_6.z * device.y)) + v_9.t.x), (((m_6.y * device.x) + (m_6.w * device.y)) + v_9.t.y));
}

float erf(float x_5)
{
    float a_13 = abs(x_5);
    float t_13 = (1.0 / (1.0 + (0.3275911 * a_13)));
    float y_8 = (1.0 - ((((((((((1.0614054 * t_13) - 1.4531521) * t_13) + 1.4214138) * t_13) - 0.28449672) * t_13) + 0.2548296) * t_13) * exp((-(a_13) * a_13))));
    return (float(sign(x_5)) * y_8);
}

float corner_inset(float rx_1, float ry_1, float dy, float smoothness_1)
{
    bool local_61 = (bool)0;
    bool local_62 = (bool)0;
    bool local_63 = (bool)0;
    float t_5 = (float)0;
    int i_11 = int(0);

    if (!((rx_1 <= 0.0))) {
        local_61 = (ry_1 <= 0.0);
    } else {
        local_61 = true;
    }
    bool _e12 = local_61;
    if (!(_e12)) {
        local_62 = (dy >= ry_1);
    } else {
        local_62 = true;
    }
    bool _e18 = local_62;
    if (_e18) {
        return 0.0;
    }
    float v_21 = clamp(((ry_1 - dy) / ry_1), 0.0, 1.0);
    if ((smoothness_1 == 0.0)) {
        local_63 = (rx_1 == ry_1);
    } else {
        local_63 = false;
    }
    bool _e31 = local_63;
    if (_e31) {
        return (rx_1 * (1.0 - sqrt(max((1.0 - (v_21 * v_21)), 0.0))));
    }
    const float _e41 = corner_control(smoothness_1);
    t_5 = v_21;
    bool loop_init_9 = true;
    [loop] while(true) {
        if (!loop_init_9) {
            int _e66 = i_11;
            i_11 = asint(asuint(_e66) + asuint(int(1)));
        }
        loop_init_9 = false;
        int _e45 = i_11;
        if ((_e45 < int(6))) {
        } else {
            break;
        }
        {
            float _e48 = t_5;
            const float _e51 = cubic_axis((1.0 - _e48), _e41);
            float f_2 = (_e51 - v_21);
            float _e53 = t_5;
            const float _e56 = cubic_tangent((1.0 - _e53), _e41);
            float derivative_1 = -(_e56);
            if ((derivative_1 == 0.0)) {
                break;
            }
            float _e60 = t_5;
            t_5 = clamp((_e60 - (f_2 / derivative_1)), 0.0, 1.0);
        }
    }
    float _e69 = t_5;
    const float _e70 = cubic_axis(_e69, _e41);
    return (rx_1 * (1.0 - _e70));
}

float blurred_shape(Shape s_7, float2 p_10, float sigma)
{
    float total = 0.0;
    int band = int(0);
    float lo_3 = (float)0;
    float hi_5 = (float)0;
    int i_12 = (int)0;
    float3 left_corner = (float3)0;
    float3 right_corner = (float3)0;

    float left_2 = s_7.rect.x;
    float top_1 = s_7.rect.y;
    float right_2 = (s_7.rect.x + s_7.rect.z);
    float bottom_2 = (s_7.rect.y + s_7.rect.w);
    float k_6 = (1.0 / (sigma * 1.4142135));
    float reach = (3.5 * sigma);
    float top_h = max(s_7.ry.x, s_7.ry.y);
    float bottom_h = max(s_7.ry.z, s_7.ry.w);
    float mid_top = (top_1 + top_h);
    float mid_bottom = (bottom_2 - bottom_h);
    if ((mid_bottom > mid_top)) {
        const float _e41 = erf(((right_2 - p_10.x) * k_6));
        const float _e45 = erf(((left_2 - p_10.x) * k_6));
        float fx = (_e41 - _e45);
        const float _e50 = erf(((mid_bottom - p_10.y) * k_6));
        const float _e54 = erf(((mid_top - p_10.y) * k_6));
        float fy = (_e50 - _e54);
        total = ((fx * fy) * 0.25);
    }
    bool loop_init_10 = true;
    [loop] while(true) {
        if (!loop_init_10) {
            int _e186 = band;
            band = asint(asuint(_e186) + asuint(int(1)));
        }
        loop_init_10 = false;
        int _e61 = band;
        if ((_e61 < int(2))) {
        } else {
            break;
        }
        {
            lo_3 = top_1;
            hi_5 = mid_top;
            int _e66 = band;
            if ((_e66 == int(1))) {
                lo_3 = max(mid_bottom, mid_top);
                hi_5 = bottom_2;
            }
            float _e70 = lo_3;
            lo_3 = max(_e70, (p_10.y - reach));
            float _e74 = hi_5;
            hi_5 = min(_e74, (p_10.y + reach));
            float _e78 = hi_5;
            float _e79 = lo_3;
            if (!((_e78 > _e79))) {
                continue;
            }
            float _e82 = hi_5;
            float _e83 = lo_3;
            float step_1 = ((_e82 - _e83) / 8.0);
            i_12 = int(0);
            bool loop_init_11 = true;
            [loop] while(true) {
                if (!loop_init_11) {
                    int _e183 = i_12;
                    i_12 = asint(asuint(_e183) + asuint(int(1)));
                }
                loop_init_11 = false;
                int _e89 = i_12;
                if ((_e89 < int(8))) {
                } else {
                    break;
                }
                {
                    float _e92 = lo_3;
                    int _e93 = i_12;
                    float y_9 = (_e92 + ((float(_e93) + 0.5) * step_1));
                    float from_top = (y_9 - top_1);
                    float from_bottom = (bottom_2 - y_9);
                    left_corner = (0.0).xxx;
                    right_corner = (0.0).xxx;
                    if ((from_top < s_7.ry.x)) {
                        left_corner = float3(s_7.rx.x, s_7.ry.x, from_top);
                    } else {
                        if ((from_bottom < s_7.ry.w)) {
                            left_corner = float3(s_7.rx.w, s_7.ry.w, from_bottom);
                        }
                    }
                    if ((from_top < s_7.ry.y)) {
                        right_corner = float3(s_7.rx.y, s_7.ry.y, from_top);
                    } else {
                        if ((from_bottom < s_7.ry.z)) {
                            right_corner = float3(s_7.rx.z, s_7.ry.z, from_bottom);
                        }
                    }
                    float _e140 = left_corner.x;
                    float _e142 = left_corner.y;
                    float _e144 = left_corner.z;
                    const float _e146 = corner_inset(_e140, _e142, _e144, s_7.smoothness);
                    float _e148 = right_corner.x;
                    float _e150 = right_corner.y;
                    float _e152 = right_corner.z;
                    const float _e154 = corner_inset(_e148, _e150, _e152, s_7.smoothness);
                    float l_6 = (left_2 + _e146);
                    float r_6 = (right_2 - _e154);
                    if ((r_6 > l_6)) {
                        const float _e161 = erf(((r_6 - p_10.x) * k_6));
                        const float _e165 = erf(((l_6 - p_10.x) * k_6));
                        float fx_1 = (_e161 - _e165);
                        float d_4 = ((y_9 - p_10.y) / sigma);
                        float weight_2 = (exp(((-0.5 * d_4) * d_4)) / (2.5066283 * sigma));
                        float _e177 = total;
                        total = (_e177 + (((fx_1 * 0.5) * weight_2) * step_1));
                    }
                }
            }
        }
    }
    float _e189 = total;
    return clamp(_e189, 0.0, 1.0);
}

Shape drawn_shape(Varyings v_10, bool inner)
{
    Shape outer = ConstructShape(v_10.rect, v_10.rx, v_10.ry, v_10.t.z);
    if (inner) {
        const Shape _e12 = inner_shape(outer, max(v_10.p, (0.0).xxxx));
        const Shape shape_2 = _e12;
        return shape_2;
    }
    const Shape shape_3 = outer;
    return shape_3;
}

float2 shape_pair(Varyings v_11, uint kind, float2 local_64)
{
    int count_2 = int(1);
    bool local_65 = (bool)0;
    bool local_66 = (bool)0;
    bool local_67 = (bool)0;
    float2 result = (0.0).xx;
    int n_1 = int(0);
    Shape s_8 = (Shape)0;

    uint flags_1 = v_11.ids.x;
    if ((kind == KIND_BORDER)) {
        local_65 = ((flags_1 & 24576u) == 0u);
    } else {
        local_65 = false;
    }
    bool solid_border = local_65;
    if (!(solid_border)) {
        if ((kind == KIND_SHADOW)) {
            local_67 = ((flags_1 & HARD) != 0u);
        } else {
            local_67 = false;
        }
        bool _e29 = local_67;
        local_66 = _e29;
    } else {
        local_66 = true;
    }
    bool _e31 = local_66;
    if (_e31) {
        count_2 = int(2);
    }
    bool loop_init_12 = true;
    [loop] while(true) {
        if (!loop_init_12) {
            int _e69 = n_1;
            n_1 = asint(asuint(_e69) + asuint(int(1)));
        }
        loop_init_12 = false;
        int _e38 = n_1;
        int _e39 = count_2;
        if ((_e38 < _e39)) {
        } else {
            break;
        }
        {
            s_8 = ConstructShape(v_11.rect, v_11.rx, v_11.ry, v_11.t.z);
            int _e48 = n_1;
            if ((_e48 == int(1))) {
                if ((kind == KIND_BORDER)) {
                    const Shape _e54 = drawn_shape(v_11, true);
                    s_8 = _e54;
                } else {
                    s_8 = ConstructShape(v_11.p, v_11.q, v_11.q, v_11.t.z);
                }
            }
            Shape _e61 = s_8;
            const float _e63 = shape_coverage(_e61, local_64, v_11.m);
            int _e64 = n_1;
            if ((_e64 == int(0))) {
                result.x = _e63;
            } else {
                result.y = _e63;
            }
        }
    }
    float2 _e72 = result;
    return _e72;
}

float2 clip_pair(Varyings v_12, uint kind_1, float2 device_1)
{
    float2 result_1 = (1.0).xx;
    bool local_68 = (bool)0;
    bool local_69 = (bool)0;
    bool local_70 = (bool)0;
    int count_3 = int(1);
    bool local_71 = (bool)0;
    int n_2 = int(0);
    Shape s_9 = (Shape)0;

    if ((v_12.ids.z == NONE)) {
        float2 _e10 = result_1;
        return _e10;
    }
    if (!((kind_1 == KIND_FILL))) {
        local_68 = (kind_1 == KIND_IMAGE);
    } else {
        local_68 = true;
    }
    bool _e19 = local_68;
    if (!(_e19)) {
        local_69 = (kind_1 == KIND_BORDER);
    } else {
        local_69 = true;
    }
    bool shaped = local_69;
    if (shaped) {
        local_70 = all((v_12.m == float4(1.0, 0.0, 0.0, 1.0)));
    } else {
        local_70 = false;
    }
    bool moved = local_70;
    if ((kind_1 == KIND_BORDER)) {
        local_71 = ((v_12.ids.x & 24576u) == 0u);
    } else {
        local_71 = false;
    }
    bool _e52 = local_71;
    if (_e52) {
        count_3 = int(2);
    }
    bool loop_init_13 = true;
    [loop] while(true) {
        if (!loop_init_13) {
            int _e84 = n_2;
            n_2 = asint(asuint(_e84) + asuint(int(1)));
        }
        loop_init_13 = false;
        int _e56 = n_2;
        int _e57 = count_3;
        if ((_e56 < _e57)) {
        } else {
            break;
        }
        {
            int _e59 = n_2;
            const Shape _e62 = drawn_shape(v_12, (_e59 == int(1)));
            s_9 = _e62;
            float4 _e66 = s_9.rect;
            float4 _e72 = s_9.rect;
            s_9.rect = float4((_e66.xy - v_12.t.xy), _e72.zw);
            Shape _e77 = s_9;
            const float _e78 = clip_coverage(v_12.ids.z, device_1, _e77, moved);
            int _e79 = n_2;
            if ((_e79 == int(0))) {
                result_1.x = _e78;
            } else {
                result_1.y = _e78;
            }
        }
    }
    float2 _e87 = result_1;
    return _e87;
}

typedef float2 ret_Constructarray4_float2_[4];
ret_Constructarray4_float2_ Constructarray4_float2_(float2 arg0, float2 arg1, float2 arg2, float2 arg3) {
    float2 ret[4] = { arg0, arg1, arg2, arg3 };
    return ret;
}

Sides ConstructSides(int arg0, int arg1, float arg2) {
    Sides ret = (Sides)0;
    ret.first = arg0;
    ret.second = arg1;
    ret.weight = arg2;
    return ret;
}

Sides border_sides(Varyings v_13, float2 local_72)
{
    int first = int(-1);
    int second = int(-1);
    int i_13 = int(0);
    bool local_73 = (bool)0;
    bool local_74 = (bool)0;
    float weight = 1.0;
    float2 normals[4] = Constructarray4_float2_(float2(0.0, 1.0), float2(-1.0, 0.0), float2(0.0, -1.0), float2(1.0, 0.0));

    float4 width_1 = max(v_13.p, (0.0).xxxx);
    float4 r_7 = v_13.rect;
    float4 side_distance = float4((local_72.y - r_7.y), ((r_7.x + r_7.z) - local_72.x), ((r_7.y + r_7.w) - local_72.y), (local_72.x - r_7.x));
    float4 score = (side_distance / width_1);
    bool loop_init_14 = true;
    [loop] while(true) {
        if (!loop_init_14) {
            int _e67 = i_13;
            i_13 = asint(asuint(_e67) + asuint(int(1)));
        }
        loop_init_14 = false;
        int _e31 = i_13;
        if ((_e31 < int(4))) {
        } else {
            break;
        }
        {
            int _e34 = i_13;
            if ((width_1[min(uint(_e34), 3u)] == 0.0)) {
                continue;
            }
            int _e38 = first;
            if (!((_e38 < int(0)))) {
                int _e44 = i_13;
                int _e46 = first;
                local_73 = (score[min(uint(_e44), 3u)] < score[min(uint(_e46), 3u)]);
            } else {
                local_73 = true;
            }
            bool _e50 = local_73;
            if (_e50) {
                int _e51 = first;
                second = _e51;
                int _e52 = i_13;
                first = _e52;
            } else {
                int _e53 = second;
                if (!((_e53 < int(0)))) {
                    int _e59 = i_13;
                    int _e61 = second;
                    local_74 = (score[min(uint(_e59), 3u)] < score[min(uint(_e61), 3u)]);
                } else {
                    local_74 = true;
                }
                bool _e65 = local_74;
                if (_e65) {
                    int _e66 = i_13;
                    second = _e66;
                }
            }
        }
    }
    int _e72 = second;
    if ((_e72 >= int(0))) {
        int _e89 = first;
        float2 _e91 = normals[min(uint(_e89), 3u)];
        int _e92 = first;
        int _e96 = second;
        float2 _e98 = normals[min(uint(_e96), 3u)];
        int _e99 = second;
        float2 n_5 = ((_e91 / (width_1[min(uint(_e92), 3u)]).xx) - (_e98 / (width_1[min(uint(_e99), 3u)]).xx));
        int _e104 = first;
        int _e106 = second;
        const float _e129 = half_plane((score[min(uint(_e104), 3u)] - score[min(uint(_e106), 3u)]), abs(((n_5.x * v_13.m.x) + (n_5.y * v_13.m.y))), abs(((n_5.x * v_13.m.z) + (n_5.y * v_13.m.w))));
        weight = _e129;
    }
    int _e130 = first;
    int _e131 = second;
    float _e132 = weight;
    const Sides sides_1 = ConstructSides(_e130, _e131, _e132);
    return sides_1;
}

uint correct_coverage(uint v_14, float gamma)
{
    if ((v_14 == 0u)) {
        return 0u;
    }
    const uint _e9 = byte(pow((float(v_14) / 255.0), gamma));
    return _e9;
}

float luminance_gamma(uint4 color)
{
    float lum = 0.0;

    if ((color.w != 0u)) {
        const float4 _e6 = to_unorm(color);
        const float _e10 = to_linear1_((_e6.x / _e6.w));
        const float _e16 = to_linear1_((_e6.y / _e6.w));
        const float _e23 = to_linear1_((_e6.z / _e6.w));
        lum = (((0.2126 * _e10) + (0.7152 * _e16)) + (0.0722 * _e23));
    }
    float _e27 = lum;
    float level_3 = floor(((clamp(_e27, 0.0, 1.0) * 64.0) + 0.5));
    return (0.86 - ((0.18 * level_3) / 64.0));
}

uint4 glyph_texel(uint flags, int2 uv)
{
    if (((flags & 98304u) != 0u)) {
        float4 _e8 = color_atlas.Load(int3(uv, int(0)));
        const uint4 _e9 = bytes(_e8);
        return _e9;
    }
    float4 _e12 = mask_atlas.Load(int3(uv, int(0)));
    const uint4 _e13 = bytes(_e12);
    uint a_14 = _e13.x;
    return (a_14).xxxx;
}

uint4 glyph_sample(Varyings v_15, uint kind_2, float2 device_2)
{
    int count_4 = int(1);
    int2 base = (int2)0;
    float2 uv_1 = (0.0).xx;
    float4 sum_1 = (0.0).xxxx;
    int n_3 = int(0);
    int2 at_4 = (int2)0;
    float weight_1 = (float)0;
    bool local_75 = (bool)0;
    bool local_76 = (bool)0;
    bool local_77 = (bool)0;

    base = naga_f2i32((floor(device_2) + v_15.p.xy));
    if ((kind_2 == KIND_GLYPH_AFFINE)) {
        count_4 = int(4);
        const float2 _e17 = local_point(v_15, device_2);
        float2 q_8 = (_e17 - (0.5).xx);
        float2 f_3 = floor(q_8);
        uv_1 = (q_8 - f_3);
        base = naga_f2i32(clamp(f_3, (-100000000.0).xx, (100000000.0).xx));
    }
    bool loop_init_15 = true;
    [loop] while(true) {
        if (!loop_init_15) {
            int _e121 = n_3;
            n_3 = asint(asuint(_e121) + asuint(int(1)));
        }
        loop_init_15 = false;
        int _e34 = n_3;
        int _e35 = count_4;
        if ((_e34 < _e35)) {
        } else {
            break;
        }
        {
            int2 _e37 = base;
            at_4 = _e37;
            weight_1 = 1.0;
            if ((kind_2 == KIND_GLYPH_AFFINE)) {
                int _e43 = n_3;
                int _e46 = n_3;
                int2 step_2 = int2((_e43 & int(1)), (_e46 >> 1u));
                int2 _e50 = base;
                at_4 = asint(asuint(_e50) + asuint(step_2));
                int2 size_2 = naga_f2i32(v_15.p.zw);
                int _e56 = at_4.x;
                if (!((_e56 < int(0)))) {
                    int _e63 = at_4.y;
                    local_75 = (_e63 < int(0));
                } else {
                    local_75 = true;
                }
                bool _e67 = local_75;
                if (!(_e67)) {
                    int _e72 = at_4.x;
                    local_76 = (_e72 >= size_2.x);
                } else {
                    local_76 = true;
                }
                bool _e76 = local_76;
                if (!(_e76)) {
                    int _e81 = at_4.y;
                    local_77 = (_e81 >= size_2.y);
                } else {
                    local_77 = true;
                }
                bool _e85 = local_77;
                if (_e85) {
                    continue;
                }
                float _e87 = uv_1.x;
                float _e91 = uv_1.x;
                float _e97 = uv_1.y;
                float _e101 = uv_1.y;
                weight_1 = (((step_2.x == int(1)) ? _e91 : (1.0 - _e87)) * ((step_2.y == int(1)) ? _e101 : (1.0 - _e97)));
                int2 _e107 = at_4;
                at_4 = asint(asuint(_e107) + asuint(naga_f2i32(v_15.p.xy)));
            }
            float4 _e112 = sum_1;
            int2 _e115 = at_4;
            const uint4 _e116 = glyph_texel(v_15.ids.x, _e115);
            float _e118 = weight_1;
            sum_1 = (_e112 + (float4(_e116) * _e118));
        }
    }
    float4 _e124 = sum_1;
    return naga_f2u32((_e124 + (0.5).xxxx));
}

Pixel glyph_pixel(Varyings v_16, uint4 texel, uint4 color_1, uint coverage)
{
    float gamma_1 = (float)0;
    uint3 t_6 = (uint3)0;
    bool local_78 = (bool)0;

    uint flags_2 = v_16.ids.x;
    if (((flags_2 & FORMAT_BGRA) != 0u)) {
        const uint4 _e10 = scale_px(texel, coverage);
        const Pixel _e11 = solid_pixel(_e10);
        const Pixel pixel_2 = _e11;
        return pixel_2;
    }
    gamma_1 = v_16.t.w;
    if ((v_16.ids.y != NONE)) {
        const float _e19 = luminance_gamma(color_1);
        gamma_1 = _e19;
    }
    t_6 = texel.xyz;
    if (((flags_2 & LCD) == 0u)) {
        local_78 = ((flags_2 & FORMAT_LCD) != 0u);
    } else {
        local_78 = false;
    }
    bool _e33 = local_78;
    if (_e33) {
        t_6 = (naga_div((((texel.x + (2u * texel.y)) + texel.z) + 2u), 4u)).xxx;
    }
    uint _e47 = t_6.x;
    float _e48 = gamma_1;
    const uint _e49 = correct_coverage(_e47, _e48);
    const uint _e50 = mul255_(_e49, coverage);
    uint _e52 = t_6.y;
    float _e53 = gamma_1;
    const uint _e54 = correct_coverage(_e52, _e53);
    const uint _e55 = mul255_(_e54, coverage);
    uint _e57 = t_6.z;
    float _e58 = gamma_1;
    const uint _e59 = correct_coverage(_e57, _e58);
    const uint _e60 = mul255_(_e59, coverage);
    uint3 mask = uint3(_e50, _e55, _e60);
    if (((flags_2 & LCD) != 0u)) {
        const uint _e68 = mul255_(color_1.x, mask.x);
        const uint _e71 = mul255_(color_1.y, mask.y);
        const uint _e74 = mul255_(color_1.z, mask.z);
        uint4 src = uint4(_e68, _e71, _e74, 0u);
        const uint _e79 = mul255_(color_1.w, mask.x);
        const uint _e82 = mul255_(color_1.w, mask.y);
        const uint _e85 = mul255_(color_1.w, mask.z);
        uint4 alpha = uint4(_e79, _e82, _e85, 0u);
        const float4 _e88 = to_unorm(src);
        const float4 _e89 = to_unorm(alpha);
        const Pixel pixel_3 = ConstructPixel(_e88, _e89);
        return pixel_3;
    }
    const uint4 _e92 = scale_px(color_1, mask.x);
    const Pixel _e93 = solid_pixel(_e92);
    const Pixel pixel_4 = _e93;
    return pixel_4;
}

float2 image_point(float4 q_1, float2 t_7, float2 corner, float2 device_3, float2 local_79, bool use_corner)
{
    if (use_corner) {
        return (corner + (q_1.xw * local_79));
    }
    return float2((((q_1.x * device_3.x) + (q_1.z * device_3.y)) + t_7.x), (((q_1.y * device_3.x) + (q_1.w * device_3.y)) + t_7.y));
}

Sample ZeroValueSample() {
    return (Sample)0;
}

Pixel shade(Varyings v_17)
{
    Varyings u_1 = (Varyings)0;
    float2 cover = (0.0).xx;
    Sides sides = ConstructSides(int(-1), int(-1), 1.0);
    uint4 texel_1 = (0u).xxxx;
    int paints = int(1);
    float4 extra = (0.0).xxxx;
    bool local_80 = (bool)0;
    bool local_81 = (bool)0;
    bool local_82 = (bool)0;
    float ring = 0.0;
    float outside = 0.0;
    float dash = (float)0;
    bool local_83 = (bool)0;
    Sample direct_1 = ZeroValueSample();
    float2 corner_1 = (float2)0;
    bool local_84 = (bool)0;
    uint opacity = 255u;
    uint4 color_2 = (0u).xxxx;
    uint4 other = (0u).xxxx;
    uint4 fill = (0u).xxxx;
    int n_4 = int(0);
    uint record = (uint)0;
    float4 inline_color_1 = (float4)0;
    bool sampled = (bool)0;
    int side = (int)0;
    bool local_85 = (bool)0;
    float area = 0.0;
    float m8_ = (float)0;
    float side_1 = (float)0;
    bool local_86 = (bool)0;
    bool local_87 = (bool)0;
    float t_8 = 0.0;

    float2 _e5 = globals.origin;
    float2 device_4 = (v_17.position.xy + _e5);
    uint flags_3 = v_17.ids.x;
    uint kind_5 = (flags_3 & 255u);
    const Pixel _e13 = solid_pixel((0u).xxxx);
    u_1 = v_17;
    u_1.rect = float4(0.0, 0.0, v_17.rect.zw);
    if ((kind_5 == KIND_SHADOW)) {
        u_1.p = float4((v_17.p.xy - v_17.rect.xy), v_17.p.zw);
    }
    const float2 _e32 = local_point(v_17, device_4);
    float2 local_88 = (_e32 - v_17.rect.xy);
    bool patterned = ((flags_3 & 24576u) != 0u);
    if (!((kind_5 == KIND_FILL))) {
        local_80 = (kind_5 == KIND_IMAGE);
    } else {
        local_80 = true;
    }
    bool _e64 = local_80;
    if (_e64) {
        Varyings _e65 = u_1;
        const float2 _e66 = shape_pair(_e65, kind_5, local_88);
        cover = _e66;
        float _e68 = cover.x;
        if ((_e68 == 0.0)) {
            const Pixel pixel_5 = _e13;
            return pixel_5;
        }
    } else {
        if ((kind_5 == KIND_BORDER)) {
            Varyings _e73 = u_1;
            const float2 _e74 = shape_pair(_e73, kind_5, local_88);
            cover = _e74;
            float _e76 = cover.x;
            if ((_e76 <= 0.0)) {
                const Pixel pixel_6 = _e13;
                return pixel_6;
            }
            if (((flags_3 & ONE_BRUSH) == 0u)) {
                Varyings _e83 = u_1;
                const Sides _e84 = border_sides(_e83, local_88);
                sides = _e84;
                int _e86 = sides.second;
                if ((_e86 >= int(0))) {
                    paints = int(2);
                }
            }
            if (!(patterned)) {
                local_81 = ((flags_3 & FILL) != 0u);
            } else {
                local_81 = true;
            }
            bool _e98 = local_81;
            if (_e98) {
                const float4 _e101 = data(v_17.ids.w);
                extra = _e101;
            }
        } else {
            if ((kind_5 == KIND_SHADOW)) {
                Varyings _e104 = u_1;
                const float2 _e105 = shape_pair(_e104, kind_5, local_88);
                cover = _e105;
                float _e107 = cover.x;
                if ((_e107 == (((flags_3 & INSET) != 0u) ? 0.0 : 1.0))) {
                    const Pixel pixel_7 = _e13;
                    return pixel_7;
                }
                paints = int(0);
                if (((flags_3 & HARD) == 0u)) {
                    float sigma_1 = sqrt(((v_17.t.w * v_17.t.w) + 0.083333336));
                    float4 _e131 = u_1.p;
                    const float _e137 = blurred_shape(ConstructShape(_e131, v_17.q, v_17.q, v_17.t.z), local_88, sigma_1);
                    cover.y = _e137;
                }
            } else {
                if (!((kind_5 == KIND_GLYPH))) {
                    local_82 = (kind_5 == KIND_GLYPH_AFFINE);
                } else {
                    local_82 = true;
                }
                bool _e146 = local_82;
                if (_e146) {
                    const uint4 _e147 = glyph_sample(v_17, kind_5, device_4);
                    texel_1 = _e147;
                    uint4 _e148 = texel_1;
                    if (all((_e148 == (0u).xxxx))) {
                        const Pixel pixel_8 = _e13;
                        return pixel_8;
                    }
                    if (((flags_3 & FORMAT_BGRA) != 0u)) {
                        paints = int(0);
                    }
                } else {
                    int2 uv_4 = naga_f2i32((floor(device_4) + v_17.p.xy));
                    if (((flags_3 & LARGE) != 0u)) {
                        float4 _e170 = color_atlas.Load(int3(uv_4, int(0)));
                        cover.x = _e170.x;
                    } else {
                        float4 _e175 = mask_atlas.Load(int3(uv_4, int(0)));
                        cover.x = _e175.x;
                    }
                    float _e178 = cover.x;
                    if ((_e178 == 0.0)) {
                        const Pixel pixel_9 = _e13;
                        return pixel_9;
                    }
                }
            }
        }
    }
    const float2 _e181 = clip_pair(v_17, kind_5, device_4);
    float clip_ = _e181.x;
    if ((clip_ == 0.0)) {
        const Pixel pixel_10 = _e13;
        return pixel_10;
    }
    if ((kind_5 == KIND_BORDER)) {
        float _e192 = cover.x;
        outside = (_e192 * clip_);
        if (patterned) {
            float4 _e195 = extra;
            int2 uv_5 = naga_f2i32((floor(device_4) + _e195.xy));
            float4 _e201 = mask_atlas.Load(int3(uv_5, int(0)));
            dash = _e201.x;
            if (((flags_3 & LARGE) != 0u)) {
                float4 _e210 = color_atlas.Load(int3(uv_5, int(0)));
                dash = _e210.x;
            }
            float _e212 = dash;
            float _e214 = cover.x;
            float _e216 = outside;
            float _e218 = cover.x;
            ring = (min(_e212, _e214) * (_e216 / _e218));
        } else {
            float _e221 = outside;
            float _e223 = cover.y;
            ring = max((_e221 - (_e223 * _e181.y)), 0.0);
        }
        float _e229 = ring;
        if ((_e229 == 0.0)) {
            local_83 = ((flags_3 & FILL) == 0u);
        } else {
            local_83 = false;
        }
        bool _e239 = local_83;
        if (_e239) {
            const Pixel pixel_11 = _e13;
            return pixel_11;
        }
    }
    bool upright = all((v_17.m == float4(1.0, 0.0, 0.0, 1.0)));
    if ((kind_5 == KIND_IMAGE)) {
        float4 q_9 = v_17.q;
        corner_1 = v_17.p.xy;
        if ((v_17.ids.y != NONE)) {
            const float4 _e262 = data(v_17.ids.y);
            corner_1 = _e262.xy;
        }
        float2 _e267 = corner_1;
        if (upright) {
            local_84 = ((flags_3 & CORNER) != 0u);
        } else {
            local_84 = false;
        }
        bool _e275 = local_84;
        const float2 _e276 = image_point(q_9, v_17.color.xy, _e267, device_4, local_88, _e275);
        direct_1.p = _e276;
        direct_1.size = int2(int((v_17.ids.w & 65535u)), int((v_17.ids.w >> 16u)));
        direct_1.source = v_17.p;
        direct_1.nearest = ((flags_3 & NEAREST) != 0u);
        direct_1.lod = v_17.t.w;
        direct_1.levels = naga_f2u32(v_17.color.z);
    }
    if (((flags_3 & IMAGE_FILL) != 0u)) {
        float _e310 = extra.w;
        uint at_7 = naga_f2u32(_e310);
        const float4 _e312 = data(at_7);
        const float4 _e315 = data((at_7 + 1u));
        const float4 _e318 = data((at_7 + 3u));
        const float4 _e323 = data((at_7 + 4u));
        const float2 _e325 = image_point(_e312, _e315.xy, _e323.xy, device_4, local_88, upright);
        direct_1.p = _e325;
        direct_1.size = naga_f2i32(_e318.xy);
        const float4 _e332 = data((at_7 + 2u));
        direct_1.source = _e332;
        direct_1.nearest = (_e318.w != 0.0);
        direct_1.lod = _e318.z;
        direct_1.levels = naga_f2u32(_e315.z);
        opacity = naga_f2u32(_e315.w);
    }
    bool loop_init_16 = true;
    [loop] while(true) {
        if (!loop_init_16) {
            int _e410 = n_4;
            n_4 = asint(asuint(_e410) + asuint(int(1)));
        }
        loop_init_16 = false;
        int _e355 = n_4;
        if ((_e355 < int(3))) {
        } else {
            break;
        }
        {
            record = v_17.ids.y;
            inline_color_1 = v_17.color;
            sampled = (kind_5 == KIND_IMAGE);
            int _e366 = n_4;
            if ((_e366 < int(2))) {
                int _e369 = n_4;
                int _e370 = paints;
                if ((_e369 >= _e370)) {
                    continue;
                }
                int _e373 = sides.first;
                if ((_e373 >= int(0))) {
                    int _e377 = sides.first;
                    side = _e377;
                    int _e379 = n_4;
                    if ((_e379 == int(1))) {
                        int _e383 = sides.second;
                        side = _e383;
                    }
                    int _e385 = side;
                    const uint _e387 = index_of(v_17.q[min(uint(_e385), 3u)]);
                    record = _e387;
                }
            } else {
                if (((flags_3 & FILL) == 0u)) {
                    continue;
                }
                float _e393 = extra.z;
                const uint _e394 = index_of(_e393);
                record = _e394;
                sampled = ((flags_3 & IMAGE_FILL) != 0u);
            }
            uint _e399 = record;
            float4 _e400 = inline_color_1;
            bool _e401 = sampled;
            Sample _e402 = direct_1;
            const uint4 _e403 = paint_color(_e399, device_4, _e400, _e401, _e402);
            int _e404 = n_4;
            if ((_e404 == int(0))) {
                color_2 = _e403;
            } else {
                int _e407 = n_4;
                if ((_e407 == int(1))) {
                    other = _e403;
                } else {
                    fill = _e403;
                }
            }
        }
    }
    if (!((kind_5 == KIND_GLYPH))) {
        local_85 = (kind_5 == KIND_GLYPH_AFFINE);
    } else {
        local_85 = true;
    }
    bool _e421 = local_85;
    if (_e421) {
        uint4 _e422 = texel_1;
        uint4 _e423 = color_2;
        const uint _e424 = byte(clip_);
        const Pixel _e425 = glyph_pixel(v_17, _e422, _e423, _e424);
        const Pixel pixel_12 = _e425;
        return pixel_12;
    }
    if ((kind_5 == KIND_SHADOW)) {
        bool inset = ((flags_3 & INSET) != 0u);
        if (((flags_3 & HARD) != 0u)) {
            float _e439 = cover.x;
            float _e441 = cover.y;
            float overlap_1 = min(_e439, _e441);
            float _e444 = cover.y;
            float _e446 = cover.x;
            area = ((inset ? _e446 : _e444) - overlap_1);
        } else {
            float _e450 = cover.y;
            const uint _e451 = byte(_e450);
            m8_ = float(_e451);
            float _e455 = cover.x;
            side_1 = (1.0 - _e455);
            if (inset) {
                float _e459 = m8_;
                m8_ = (255.0 - _e459);
                float _e463 = cover.x;
                side_1 = _e463;
            }
            float _e464 = m8_;
            float _e467 = side_1;
            area = ((_e464 / 255.0) * _e467);
        }
        const uint4 _e470 = bytes(v_17.color);
        float _e471 = area;
        const uint _e475 = byte((max(_e471, 0.0) * clip_));
        const uint4 _e476 = scale_px(_e470, _e475);
        const Pixel _e477 = solid_pixel(_e476);
        const Pixel pixel_13 = _e477;
        return pixel_13;
    }
    if ((kind_5 == KIND_IMAGE)) {
        uint4 _e480 = color_2;
        const uint4 _e484 = scale_px(_e480, naga_f2u32(v_17.color.w));
        float _e486 = cover.x;
        const uint _e488 = byte((_e486 * clip_));
        const uint4 _e489 = scale_px(_e484, _e488);
        const Pixel _e490 = solid_pixel(_e489);
        const Pixel pixel_14 = _e490;
        return pixel_14;
    }
    if ((kind_5 != KIND_BORDER)) {
        uint4 _e493 = color_2;
        float _e495 = cover.x;
        const uint _e497 = byte((_e495 * clip_));
        const uint4 _e498 = scale_px(_e493, _e497);
        const Pixel _e499 = solid_pixel(_e498);
        const Pixel pixel_15 = _e499;
        return pixel_15;
    }
    int _e501 = sides.second;
    if ((_e501 >= int(0))) {
        float _e507 = sides.weight;
        local_86 = (_e507 != 1.0);
    } else {
        local_86 = false;
    }
    bool _e511 = local_86;
    if (_e511) {
        uint4 _e512 = color_2;
        const float4 _e513 = to_unorm(_e512);
        uint4 _e514 = other;
        const float4 _e515 = to_unorm(_e514);
        float _e518 = sides.weight;
        const uint4 _e521 = pack_premul((_e515 + ((_e513 - _e515) * _e518)));
        color_2 = _e521;
    }
    if (((flags_3 & ONE_BRUSH) == 0u)) {
        int _e529 = sides.first;
        local_87 = (_e529 < int(0));
    } else {
        local_87 = false;
    }
    bool _e533 = local_87;
    if (_e533) {
        color_2 = (0u).xxxx;
    }
    if (((flags_3 & FILL) == 0u)) {
        uint4 _e540 = color_2;
        float _e541 = ring;
        const uint _e542 = byte(_e541);
        const uint4 _e543 = scale_px(_e540, _e542);
        const Pixel _e544 = solid_pixel(_e543);
        const Pixel pixel_16 = _e544;
        return pixel_16;
    }
    uint4 _e545 = fill;
    uint _e546 = opacity;
    const uint4 _e547 = scale_px(_e545, _e546);
    uint4 _e548 = color_2;
    uint _e551 = color_2.w;
    const uint4 _e553 = scale_px(_e547, (255u - _e551));
    uint4 over = (_e548 + _e553);
    float _e557 = outside;
    if ((_e557 > 0.0)) {
        float _e560 = ring;
        float _e561 = outside;
        t_8 = (_e560 / _e561);
    }
    const float4 _e563 = to_unorm(_e547);
    const float4 _e564 = to_unorm(over);
    float _e565 = t_8;
    float _e567 = outside;
    float4 mixed = (lerp(_e563, _e564, _e565) * _e567);
    const uint4 _e569 = pack_premul(mixed);
    const Pixel _e570 = solid_pixel(_e569);
    const Pixel pixel_17 = _e570;
    return pixel_17;
}

VertexOutput_vs_main vs_main(uint vertex : SV_VertexID, Instance i)
{
    Varyings out_ = (Varyings)0;

    float2 corner_7 = float2(float((vertex & 1u)), float(((vertex >> 1u) & 1u)));
    float2 device_5 = lerp(i.bounds.xy, i.bounds.zw, corner_7);
    float2 _e18 = globals.origin;
    float2 _e22 = globals.size;
    float2 ndc = ((((device_5 - _e18) / _e22) * 2.0) - (1.0).xx);
    out_.position = float4(ndc.x, -(ndc.y), 0.0, 1.0);
    out_.rect = i.rect;
    out_.rx = i.rx;
    out_.ry = i.ry;
    out_.m = i.m;
    out_.t = i.t;
    out_.color = i.color;
    out_.p = i.p;
    out_.q = i.q;
    out_.ids = i.ids;
    Varyings _e55 = out_;
    const Varyings varyings = _e55;
    const VertexOutput_vs_main varyings_1 = { varyings.rect, varyings.rx, varyings.ry, varyings.m, varyings.t, varyings.color, varyings.p, varyings.q, varyings.ids, varyings.position };
    return varyings_1;
}

Outputs ConstructOutputs(float4 arg0, float4 arg1) {
    Outputs ret = (Outputs)0;
    ret.color = arg0;
    ret.mask = arg1;
    return ret;
}

Outputs fs_main(FragmentInput_fs_main fragmentinput_fs_main)
{
    Varyings v = { float4(fragmentinput_fs_main.position_1.xyz, 1.0 / fragmentinput_fs_main.position_1.w), fragmentinput_fs_main.rect_1, fragmentinput_fs_main.rx_3, fragmentinput_fs_main.ry_3, fragmentinput_fs_main.m_4, fragmentinput_fs_main.t_10, fragmentinput_fs_main.color_4, fragmentinput_fs_main.p_12, fragmentinput_fs_main.q_3, fragmentinput_fs_main.ids_1 };
    const Pixel _e1 = shade(v);
    const Outputs outputs = ConstructOutputs(_e1.color, _e1.mask);
    return outputs;
}
