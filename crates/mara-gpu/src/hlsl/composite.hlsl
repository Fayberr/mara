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

struct Composite {
    float4 bounds;
    float4 work;
    float4 below;
    float4 inverse0_;
    float4 inverse1_;
    float4 inverse2_;
    float4 lines[4];
    float4 source;
    uint4 ids;
    float4 opacity;
    float4 shape;
    float4 radii;
};

struct Line {
    float2 n;
    float offset;
    int _end_pad_0;
};

struct Sampled {
    uint4 color;
    float coverage;
    int _end_pad_0;
    int _end_pad_1;
    int _end_pad_2;
};

static const uint DATA_WIDTH = 1024u;
static const uint NONE = 4294967295u;
static const float TAU = 6.2831855;
static const uint PROJECTED = 1u;
static const uint HAS_QUAD = 2u;
static const uint LUMINANCE = 4u;

cbuffer globals : register(b0) { Globals globals; }
Texture2D<float4> data_tex : register(t1);
Texture2D<float4> mask_atlas : register(t2);
Texture2D<float4> image_tex : register(t3);
Texture2D<float4> layer_tex : register(t4);
Texture2D<float4> below_tex : register(t5);
cbuffer params : register(b6) { Composite params; }

struct FragmentInput_fs_main {
    float4 position_1 : SV_Position;
};

uint naga_mod(uint lhs, uint rhs) {
    return lhs % (rhs == 0u ? 1u : rhs);
}

uint naga_div(uint lhs, uint rhs) {
    return lhs / (rhs == 0u ? 1u : rhs);
}

float4 data(uint i)
{
    float4 _e10 = data_tex.Load(int3(int2(int(naga_mod(i, DATA_WIDTH)), int(naga_div(i, DATA_WIDTH))), int(0)));
    return _e10;
}

uint naga_f2u32(float value) {
    return uint(clamp(value, 0.0, 4294967000.0));
}

uint index_of(float v)
{
    if ((v < 0.0)) {
        return NONE;
    }
    return naga_f2u32(v);
}

uint4 naga_f2u32(float4 value) {
    return uint4(clamp(value, 0.0, 4294967000.0));
}

uint4 bytes(float4 v_1)
{
    return naga_f2u32(((clamp(v_1, (0.0).xxxx, (1.0).xxxx) * 255.0) + (0.5).xxxx));
}

uint byte(float v_2)
{
    return naga_f2u32(((clamp(v_2, 0.0, 1.0) * 255.0) + 0.5));
}

uint mul255_(uint a, uint b)
{
    uint v_8 = ((a * b) + 128u);
    return ((v_8 + (v_8 >> 8u)) >> 8u);
}

uint4 scale_px(uint4 p, uint a_1)
{
    uint4 v_9 = ((p * a_1) + (128u).xxxx);
    return ((v_9 + (v_9 >> (8u).xxxx)) >> (8u).xxxx);
}

float4 to_unorm(uint4 p_1)
{
    return (float4(p_1) / (255.0).xxxx);
}

uint4 pack_premul(float4 v_3)
{
    const uint4 _e1 = bytes(v_3);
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
    float t_5 = (p_2.y - s_1.rect.y);
    float r_3 = ((s_1.rect.x + s_1.rect.z) - p_2.x);
    float b_4 = ((s_1.rect.y + s_1.rect.w) - p_2.y);
    if ((l_3 < s_1.rx.x)) {
        local_1 = (t_5 < s_1.ry.x);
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
        const Corner corner = ConstructCorner(int(0), (s_1.rx.x - l_3), (s_1.ry.x - t_5));
        return corner;
    }
    if ((r_3 < s_1.rx.y)) {
        local_3 = (t_5 < s_1.ry.y);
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
        const Corner corner_1 = ConstructCorner(int(1), (s_1.rx.y - r_3), (s_1.ry.y - t_5));
        return corner_1;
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
        const Corner corner_2 = ConstructCorner(int(2), (s_1.rx.z - r_3), (s_1.ry.z - b_4));
        return corner_2;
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
        const Corner corner_3 = ConstructCorner(int(3), (s_1.rx.w - l_3), (s_1.ry.w - b_4));
        return corner_3;
    }
    const Corner corner_4 = ConstructCorner(int(-1), 0.0, 0.0);
    return corner_4;
}

float2 corner_sign(int i_1)
{
    bool local_9 = (bool)0;

    if (!((i_1 == int(1)))) {
        local_9 = (i_1 == int(2));
    } else {
        local_9 = true;
    }
    bool _e9 = local_9;
    float sx = (_e9 ? 1.0 : -1.0);
    float sy = ((i_1 >= int(2)) ? 1.0 : -1.0);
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
    int i_2 = int(0);

    float rx_1 = s_2.rx[min(uint(c.i), 3u)];
    float ry_1 = s_2.ry[min(uint(c.i), 3u)];
    const float2 _e9 = corner_sign(c.i);
    float x_6 = c.x;
    float y_7 = c.y;
    if ((s_2.smoothness == 0.0)) {
        local_10 = (rx_1 == ry_1);
    } else {
        local_10 = false;
    }
    bool _e19 = local_10;
    if (_e19) {
        float len_2 = sqrt(((x_6 * x_6) + (y_7 * y_7)));
        const Edge edge_2 = ConstructEdge((len_2 - rx_1), float2(((_e9.x * x_6) / len_2), ((_e9.y * y_7) / len_2)), (1.0 / rx_1));
        return edge_2;
    }
    float u_1 = (x_6 / rx_1);
    float v_10 = (y_7 / ry_1);
    const float _e38 = corner_control(s_2.smoothness);
    t_2 = (v_10 / (u_1 + v_10));
    bool loop_init = true;
    [loop] while(true) {
        if (!loop_init) {
            int _e72 = i_2;
            i_2 = asint(asuint(_e72) + asuint(int(1)));
        }
        loop_init = false;
        int _e44 = i_2;
        if ((_e44 < int(5))) {
        } else {
            break;
        }
        {
            float _e47 = t_2;
            const float _e50 = cubic_axis((1.0 - _e47), _e38);
            float _e52 = t_2;
            const float _e53 = cubic_axis(_e52, _e38);
            float f = ((_e50 * u_1) - (_e53 * v_10));
            float _e56 = t_2;
            const float _e59 = cubic_tangent((1.0 - _e56), _e38);
            float _e62 = t_2;
            const float _e63 = cubic_tangent(_e62, _e38);
            float derivative = ((-(_e59) * u_1) - (_e63 * v_10));
            float _e66 = t_2;
            t_2 = clamp((_e66 - (f / derivative)), 0.0, 1.0);
        }
    }
    float _e75 = t_2;
    const float _e76 = cubic_tangent(_e75, _e38);
    float dx = (-(_e76) * rx_1);
    float _e79 = t_2;
    const float _e82 = cubic_tangent((1.0 - _e79), _e38);
    float dy = (-(_e82) * ry_1);
    float len_3 = max(sqrt(((dx * dx) + (dy * dy))), 1.1754944e-38);
    float nx = (dy / len_3);
    float ny = (dx / len_3);
    float _e93 = t_2;
    const float _e94 = cubic_axis(_e93, _e38);
    float _e98 = t_2;
    const float _e101 = cubic_axis((1.0 - _e98), _e38);
    float d_2 = (((x_6 - (_e94 * rx_1)) * nx) + ((y_7 - (_e101 * ry_1)) * ny));
    float _e116 = t_2;
    float second = (((6.0 * _e38) - 6.0) + ((2.0 * (6.0 - (9.0 * _e38))) * _e116));
    float _e129 = t_2;
    float other = (((6.0 * _e38) - 6.0) + ((2.0 * (6.0 - (9.0 * _e38))) * (1.0 - _e129)));
    float _e136 = t_2;
    const float _e139 = cubic_tangent((1.0 - _e136), _e38);
    float cross_ = (((dx * other) * ry_1) + (((_e139 * ry_1) * second) * rx_1));
    const Edge edge_3 = ConstructEdge(d_2, float2((_e9.x * nx), (_e9.y * ny)), (abs(cross_) / ((len_3 * len_3) * len_3)));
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

    float a_7 = max(x, y);
    float b_5 = min(x, y);
    float t_6 = (((a_7 + b_5) * 0.5) - abs(distance_));
    if (!((a_7 == 0.0))) {
        local_11 = (t_6 <= 0.0);
    } else {
        local_11 = true;
    }
    bool _e20 = local_11;
    if (_e20) {
        tail = 0.0;
    } else {
        if ((t_6 < b_5)) {
            tail = ((t_6 * t_6) / ((2.0 * a_7) * b_5));
        } else {
            tail = ((t_6 - (b_5 * 0.5)) / a_7);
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
    float y_8 = abs(((e.n.x * m.z) + (e.n.y * m.w)));
    const float _e23 = half_plane(e.distance_, x_7, y_8);
    if (!((_e23 <= 0.0))) {
        local_12 = (_e23 >= 1.0);
    } else {
        local_12 = true;
    }
    bool _e32 = local_12;
    if (_e32) {
        return _e23;
    }
    float scale_1 = max(x_7, y_8);
    float chord = (length(float2(x_7, y_8)) / max(scale_1, 1e-6));
    float bend = (e.curve * length(m.xy));
    return max((_e23 - ((((min(bend, 1.0) * chord) * chord) * chord) / 24.0)), 0.0);
}

float corner_cut(float2 lo, float2 hi, float r)
{
    bool local_13 = (bool)0;

    float2 a_8 = clamp(lo, (0.0).xx, (r).xx);
    float2 b_6 = clamp(hi, (0.0).xx, (r).xx);
    if (!((b_6.x <= a_8.x))) {
        local_13 = (b_6.y <= a_8.y);
    } else {
        local_13 = true;
    }
    bool _e21 = local_13;
    if (_e21) {
        return 0.0;
    }
    float from_x = clamp(sqrt(max(((r - b_6.y) * (r + b_6.y)), 0.0)), a_8.x, b_6.x);
    float to_x = clamp(sqrt(max(((r - a_8.y) * (r + a_8.y)), 0.0)), a_8.x, b_6.x);
    float y_from = sqrt(max(((r - from_x) * (r + from_x)), 0.0));
    float y_to = sqrt(max(((r - to_x) * (r + to_x)), 0.0));
    float chord_1 = length(float2((to_x - from_x), (y_to - y_from)));
    float angle_1 = (2.0 * asin(min((chord_1 / (2.0 * r)), 1.0)));
    float square = (angle_1 * angle_1);
    float segment = (((((0.5 * r) * r) * angle_1) * square) * ((0.16666667 - (square / 120.0)) + ((square * square) / 5040.0)));
    float between = (((to_x - from_x) * (b_6.y - (0.5 * (y_from + y_to)))) - segment);
    return (max(between, 0.0) + ((b_6.x - to_x) * (b_6.y - a_8.y)));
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
    int i_3 = int(0);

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
                int _e200 = i_3;
                i_3 = asint(asuint(_e200) + asuint(int(1)));
            }
            loop_init_1 = false;
            int _e171 = i_3;
            if ((_e171 < int(4))) {
            } else {
                break;
            }
            {
                int _e175 = i_3;
                float r_4 = s_4.rx[min(uint(_e175), 3u)];
                if ((r_4 > 0.0)) {
                    int _e179 = i_3;
                    const float2 _e180 = corner_sign(_e179);
                    float2 center_ = (s_4.rect.xy + ((_e180 > (0.0).xx) ? (s_4.rect.zw - (r_4).xx) : (r_4).xx));
                    float2 at_4 = ((p_5 - center_) * _e180);
                    float _e195 = cut;
                    const float _e198 = corner_cut((at_4 - half_1), (at_4 + half_1), r_4);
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

    float4 rect = float4((s_5.rect.x + w.w), (s_5.rect.y + w.x), ((s_5.rect.z - w.w) - w.y), ((s_5.rect.w - w.x) - w.z));
    rx = max((s_5.rx - float4(w.w, w.y, w.y, w.w)), (0.0).xxxx);
    ry = max((s_5.ry - float4(w.x, w.x, w.z, w.z)), (0.0).xxxx);
    float _e48 = rx.x;
    float _e50 = rx.y;
    if (((_e48 + _e50) > 0.0)) {
        float _e54 = scale;
        float _e57 = rx.x;
        float _e59 = rx.y;
        scale = min(_e54, (rect.z / (_e57 + _e59)));
    }
    float _e64 = rx.z;
    float _e66 = rx.w;
    if (((_e64 + _e66) > 0.0)) {
        float _e70 = scale;
        float _e73 = rx.z;
        float _e75 = rx.w;
        scale = min(_e70, (rect.z / (_e73 + _e75)));
    }
    float _e80 = ry.x;
    float _e82 = ry.w;
    if (((_e80 + _e82) > 0.0)) {
        float _e86 = scale;
        float _e89 = ry.x;
        float _e91 = ry.w;
        scale = min(_e86, (rect.w / (_e89 + _e91)));
    }
    float _e96 = ry.y;
    float _e98 = ry.z;
    if (((_e96 + _e98) > 0.0)) {
        float _e102 = scale;
        float _e105 = ry.y;
        float _e107 = ry.z;
        scale = min(_e102, (rect.w / (_e105 + _e107)));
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
    const Shape shape_1 = ConstructShape(rect, _e120, _e121, s_5.smoothness);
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
    uint i_4 = (uint)0;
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
    i_4 = head_index;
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
            uint _e14 = i_4;
            if ((_e14 == NONE)) {
                break;
            }
            uint _e17 = i_4;
            const float4 _e18 = data(_e17);
            uint kind = naga_f2u32(_e18.x);
            bool bounded = (_e18.z != 0.0);
            own = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if ((kind == 1u)) {
                uint _e35 = i_4;
                const float4 _e38 = data((_e35 + 1u));
                uint _e39 = i_4;
                const float4 _e42 = data((_e39 + 2u));
                uint _e43 = i_4;
                const float4 _e46 = data((_e43 + 3u));
                own = ConstructShape(_e38, _e42, _e46, _e18.w);
            }
            limits = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if (bounded) {
                uint _e59 = i_4;
                const float4 _e62 = data((_e59 + 4u));
                limits.rect = _e62;
            }
            Shape _e63 = own;
            edge_1 = _e63;
            has_edge = false;
            if ((kind == 1u)) {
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
                if ((kind == 0u)) {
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
                    if ((kind == 1u)) {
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
                        Shape at_5 = ConstructShape(float4(0.0, 0.0, _e132.zw), _e138, _e140, _e142);
                        float4 _e145 = shape.rect;
                        const float _e153 = shape_coverage(at_5, (p_6 - _e145.xy), float4(1.0, 0.0, 0.0, 1.0));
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
                if ((kind == 2u)) {
                    uint _e170 = i_4;
                    const float4 _e173 = data((_e170 + 1u));
                    float2 q_1 = floor(p_6);
                    c_1 = 0.0;
                    if ((q_1.x >= _e173.x)) {
                        local_36 = (q_1.y >= _e173.y);
                    } else {
                        local_36 = false;
                    }
                    bool _e185 = local_36;
                    if (_e185) {
                        local_37 = (q_1.x < _e173.z);
                    } else {
                        local_37 = false;
                    }
                    bool _e192 = local_37;
                    if (_e192) {
                        local_38 = (q_1.y < _e173.w);
                    } else {
                        local_38 = false;
                    }
                    bool _e199 = local_38;
                    if (_e199) {
                        uint _e200 = i_4;
                        const float4 _e203 = data((_e200 + 2u));
                        int2 uv = naga_f2i32((q_1 + _e203.xy));
                        float4 _e209 = mask_atlas.Load(int3(uv, int(0)));
                        c_1 = _e209.x;
                    }
                } else {
                    if ((kind == 3u)) {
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
                    float a_9 = areas.y;
                    share = 0.0;
                    if ((a_9 > 0.0)) {
                        float _e254 = c_1;
                        share = min((_e254 / a_9), 1.0);
                        int _e258 = relation;
                        if ((_e258 == int(3))) {
                            local_40 = (a_9 < 1.0);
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
                            share = (min(_e274, a_9) / a_9);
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
            i_4 = _e289;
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

int image_texel(int i_5, float lo_2, float hi_2, int len, uint extend)
{
    int k_3 = (int)0;
    int k_4 = (int)0;

    int low = naga_f2i32(max(floor(lo_2), 0.0));
    int high = max(asint(asuint(min(naga_f2i32(ceil(hi_2)), len)) - asuint(int(1))), low);
    int count_3 = asint(asuint(asint(asuint(high) - asuint(low))) + asuint(int(1)));
    if ((extend == 1u)) {
        k_3 = naga_mod(asint(asuint(i_5) - asuint(low)), count_3);
        int _e23 = k_3;
        if ((_e23 < int(0))) {
            int _e26 = k_3;
            k_3 = asint(asuint(_e26) + asuint(count_3));
        }
        int _e28 = k_3;
        return asint(asuint(_e28) + asuint(low));
    }
    if ((extend == 2u)) {
        k_4 = naga_mod(asint(asuint(i_5) - asuint(low)), asint(asuint(int(2)) * asuint(count_3)));
        int _e37 = k_4;
        if ((_e37 < int(0))) {
            int _e40 = k_4;
            k_4 = asint(asuint(_e40) + asuint(asint(asuint(int(2)) * asuint(count_3))));
        }
        int _e44 = k_4;
        int _e47 = k_4;
        return asint(asuint(low) + asuint(min(_e44, asint(asuint(asint(asuint(asint(asuint(int(2)) * asuint(count_3))) - asuint(_e47))) - asuint(int(1))))));
    }
    return clamp(i_5, low, high);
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
    float2 q_2 = (p_7 - (0.5).xx);
    float2 f_1 = floor(q_2);
    float2 uv_1 = (q_2 - f_1);
    int2 i_12 = naga_f2i32(clamp(f_1, (-100000000.0).xx, (100000000.0).xx));
    const float4 _e16 = image_fetch(l_1, i_12.x, i_12.y, extend_2);
    const float4 _e21 = image_fetch(l_1, asint(asuint(i_12.x) + asuint(int(1))), i_12.y, extend_2);
    const float4 _e26 = image_fetch(l_1, i_12.x, asint(asuint(i_12.y) + asuint(int(1))), extend_2);
    const float4 _e33 = image_fetch(l_1, asint(asuint(i_12.x) + asuint(int(1))), asint(asuint(i_12.y) + asuint(int(1))), extend_2);
    float4 top = (_e16 + ((_e21 - _e16) * uv_1.x));
    float4 bottom_1 = (_e26 + ((_e33 - _e26) * uv_1.x));
    return (top + ((bottom_1 - top) * uv_1.y));
}

uint4 image_sample(Sample r_1)
{
    float2 p_12 = r_1.p;
    int2 size_1 = r_1.size;
    float4 source_1 = r_1.source;
    uint2 extend_4 = r_1.extend;
    if (r_1.nearest) {
        const Level _e8 = image_level(r_1.offset, size_1, source_1, 0u);
        int2 i_13 = naga_f2i32(clamp(floor(p_12), (-100000000.0).xx, (100000000.0).xx));
        const float4 _e18 = image_fetch(_e8, i_13.x, i_13.y, extend_4);
        const uint4 _e19 = bytes(_e18);
        return _e19;
    }
    float level_2 = min(r_1.lod, float(r_1.levels));
    uint low_1 = naga_f2u32(level_2);
    float fraction = (level_2 - float(low_1));
    const Level _e28 = image_level(r_1.offset, size_1, source_1, low_1);
    const float4 _e34 = image_bilinear(_e28, (p_12 / (float((1u << low_1))).xx), extend_4);
    if ((fraction == 0.0)) {
        const uint4 _e37 = pack_premul(_e34);
        return _e37;
    }
    const Level _e41 = image_level(r_1.offset, size_1, source_1, (low_1 + 1u));
    const float4 _e47 = image_bilinear(_e41, (p_12 / (float((2u << low_1))).xx), extend_4);
    const uint4 _e51 = pack_premul((_e34 + ((_e47 - _e34) * fraction)));
    return _e51;
}

float bayer(int x_2, int y_3)
{
    uint v_4 = 0u;
    uint i_6 = 0u;

    uint ux = uint((x_2 & int(7)));
    uint uy = uint((y_3 & int(7)));
    uint xy = (ux ^ uy);
    bool loop_init_5 = true;
    [loop] while(true) {
        if (!loop_init_5) {
            uint _e40 = i_6;
            i_6 = (_e40 + 1u);
        }
        loop_init_5 = false;
        uint _e13 = i_6;
        if ((_e13 < 3u)) {
        } else {
            break;
        }
        {
            uint _e16 = v_4;
            uint _e17 = i_6;
            uint _e23 = i_6;
            v_4 = (_e16 | (((xy >> _e17) & 1u) << (5u - (2u * _e23))));
            uint _e28 = v_4;
            uint _e29 = i_6;
            uint _e35 = i_6;
            v_4 = (_e28 | (((ux >> _e29) & 1u) << (4u - (2u * _e35))));
        }
    }
    uint _e43 = v_4;
    return ((float(_e43) + 0.5) / 64.0);
}

uint3 naga_f2u32(float3 value) {
    return uint3(clamp(value, 0.0, 4294967000.0));
}

uint4 quantize_dithered(float4 v_5, int x_3, int y_4)
{
    const float _e3 = bayer(x_3, y_4);
    const uint _e5 = byte(v_5.w);
    uint3 c_11 = naga_f2u32(((clamp(v_5.xyz, (0.0).xxx, (1.0).xxx) * 255.0) + (_e3).xxx));
    return uint4(min(c_11.x, _e5), min(c_11.y, _e5), min(c_11.z, _e5), _e5);
}

float cbrt(float v_6)
{
    return (float(sign(v_6)) * pow(abs(v_6), 0.33333334));
}

float to_linear1_(float c_2)
{
    float a_10 = abs(c_2);
    if ((a_10 <= 0.04045)) {
        return (c_2 / 12.92);
    }
    return (float(sign(c_2)) * pow(((a_10 + 0.055) / 1.055), 2.4));
}

float to_srgb1_(float c_3)
{
    float a_11 = abs(c_3);
    if ((a_11 <= 0.0031308)) {
        return (c_3 * 12.92);
    }
    return (float(sign(c_3)) * ((1.055 * pow(a_11, 0.41666666)) - 0.055));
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
    float a_12 = (((1.9779985 * _e15) - (2.4285922 * _e24)) + (0.4505937 * _e33));
    float bb = (((0.025904037 * _e15) + (0.78277177 * _e24)) - (0.80867577 * _e33));
    float chroma = length(float2(a_12, bb));
    if ((chroma < 1e-6)) {
        return float3(l_4, 0.0, 0.0);
    }
    h = (atan2(bb, a_12) * 57.295776);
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
    float a_13 = (lch.y * cos(h_1));
    float b_8 = (lch.y * sin(h_1));
    float l_5 = ((lch.x + (0.39633778 * a_13)) + (0.21580376 * b_8));
    float m_3 = ((lch.x - (0.105561346 * a_13)) - (0.06385417 * b_8));
    float s_9 = ((lch.x - (0.08948418 * a_13)) - (1.2914855 * b_8));
    float l3_ = ((l_5 * l_5) * l_5);
    float m3_ = ((m_3 * m_3) * m_3);
    float s3_ = ((s_9 * s_9) * s_9);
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
    float sum_1 = (wa + wb);
    if ((sum_1 == 0.0)) {
        return (0.0).xxxx;
    }
    float left_1 = (wa / sum_1);
    float right_1 = (wb / sum_1);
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
    return float4((clamp(_e89, (0.0).xxx, (1.0).xxx) * sum_1), sum_1);
}

float euclid(float v_7, float m_2)
{
    bool local_44 = (bool)0;
    bool local_45 = (bool)0;

    if (!(!((m_2 > 0.0)))) {
        local_44 = !(((v_7 - v_7) == 0.0));
    } else {
        local_44 = true;
    }
    bool _e13 = local_44;
    if (_e13) {
        return 0.0;
    }
    float q_3 = floor((v_7 / m_2));
    if (!(((q_3 - q_3) == 0.0))) {
        return 0.0;
    }
    float r_5 = (v_7 - (m_2 * q_3));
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
    uint i_7 = 0u;
    bool local_46 = (bool)0;
    float4 value = (float4)0;

    bool loop_init_6 = true;
    [loop] while(true) {
        if (!loop_init_6) {
            uint _e22 = i_7;
            i_7 = (_e22 + 1u);
        }
        loop_init_6 = false;
        uint _e8 = i_7;
        if ((_e8 < count)) {
        } else {
            break;
        }
        {
            uint _e10 = i_7;
            const float4 _e16 = data(((at_1 + (_e10 * 3u)) + 2u));
            if ((_e16.x <= t_3)) {
                uint _e19 = i_7;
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
    float u_2 = ((t_3 - oa) / delta_1);
    const float4 _e77 = data(a_at);
    const float4 _e78 = data(b_at);
    if (!((u_2 == 0.0))) {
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
        value = (pa + ((pb - pa) * u_2));
    } else {
        const float4 _e132 = mix_oklch(_e77, _e78, u_2);
        value = _e132;
    }
    float4 _e133 = value;
    const GradSample gradsample_4 = ConstructGradSample(_e133, (0u).xxxx, false);
    return gradsample_4;
}

float4 premul_stop(float4 c_5)
{
    float a_14 = clamp(c_5.w, 0.0, 1.0);
    return float4((clamp(c_5.xyz, (0.0).xxx, (1.0).xxx) * a_14), a_14);
}

uint4 gradient_color(uint at_2, float t_in, uint extend_3, uint space_1, uint count_1, float2 dt, int x_4, int y_5)
{
    bool local_47 = (bool)0;
    float4 sum = (0.0).xxxx;
    uint i_8 = 0u;
    bool local_48 = (bool)0;
    float phase = (float)0;
    bool local_49 = (bool)0;
    uint hi_4 = 0u;
    uint i_9 = 0u;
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
    float first = _e34.x;
    const float4 _e43 = data(((at_2 + ((count_1 - 1u) * 3u)) + 2u));
    float last = _e43.x;
    float period = (last - first);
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
    float dy_1 = abs(dt.y);
    float span = (0.5 * (dx_1 + dy_1));
    if (!(((span - span) == 0.0))) {
        const uint4 _e70 = bytes(_e19);
        return _e70;
    }
    if ((period <= (dx_1 + dy_1))) {
        bool loop_init_7 = true;
        [loop] while(true) {
            if (!loop_init_7) {
                uint _e132 = i_8;
                i_8 = (_e132 + 1u);
            }
            loop_init_7 = false;
            uint _e78 = i_8;
            if (((_e78 + 1u) < count_1)) {
            } else {
                break;
            }
            {
                uint _e82 = i_8;
                const float4 _e90 = data(((at_2 + ((_e82 + 1u) * 3u)) + 2u));
                uint _e92 = i_8;
                const float4 _e98 = data(((at_2 + (_e92 * 3u)) + 2u));
                float step_ = max((_e90.x - _e98.x), 0.0);
                if ((step_ > 0.0)) {
                    local_48 = ((step_ - step_) == 0.0);
                } else {
                    local_48 = false;
                }
                bool _e111 = local_48;
                if (_e111) {
                    uint _e112 = i_8;
                    const float4 _e116 = data((at_2 + (_e112 * 3u)));
                    const float4 _e117 = premul_stop(_e116);
                    uint _e118 = i_8;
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
        const float _e143 = euclid((t_in - first), period);
        phase = _e143;
    } else {
        const float _e147 = euclid((t_in - first), (2.0 * period));
        phase = min(_e147, ((2.0 * period) - _e147));
    }
    float _e152 = phase;
    float tw = (first + _e152);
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
            const float _e180 = half_plane(-(_e178), dx_1, dy_1);
            const float4 _e181 = premul_stop(_e167);
            const uint4 _e184 = pack_premul(lerp(_e181, _e154.value, _e180));
            return _e184;
        }
        float _e185 = phase;
        if (((period - _e185) < span)) {
            float _e188 = phase;
            const float _e190 = half_plane((_e188 - period), dx_1, dy_1);
            const float4 _e191 = premul_stop(_e161);
            const uint4 _e194 = pack_premul(lerp(_e191, _e154.value, _e190));
            return _e194;
        }
    }
    bool loop_init_8 = true;
    [loop] while(true) {
        if (!loop_init_8) {
            uint _e213 = i_9;
            i_9 = (_e213 + 1u);
        }
        loop_init_8 = false;
        uint _e199 = i_9;
        if ((_e199 < count_1)) {
        } else {
            break;
        }
        {
            uint _e201 = i_9;
            const float4 _e207 = data(((at_2 + (_e201 * 3u)) + 2u));
            if ((_e207.x <= tw)) {
                uint _e210 = i_9;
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
                const float _e278 = half_plane((edge_6 - tw), dx_1, dy_1);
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
                const float _e341 = half_plane((tw - edge_7), dx_1, dy_1);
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
        uint kind_1 = naga_f2u32(_e10.x);
        if ((kind_1 == 0u)) {
            const float4 _e17 = data((at_3 + 1u));
            const uint4 _e18 = bytes(_e17);
            return _e18;
        }
        const float4 _e21 = data((at_3 + 1u));
        const float4 _e24 = data((at_3 + 2u));
        const float4 _e27 = data((at_3 + 3u));
        float2 q_4 = float2((((_e24.x * p_9.x) + (_e24.z * p_9.y)) + _e27.x), (((_e24.y * p_9.x) + (_e24.w * p_9.y)) + _e27.y));
        if ((kind_1 != 4u)) {
            if ((kind_1 == 1u)) {
                float2 d_3 = (_e21.zw - _e21.xy);
                float len2_ = dot(d_3, d_3);
                if ((len2_ > 0.0)) {
                    t_4 = (dot((q_4 - _e21.xy), d_3) / len2_);
                    if ((naga_f2u32(_e10.y) != 0u)) {
                        dt_1 = (float2(dot(d_3, _e24.xy), dot(d_3, _e24.zw)) / (len2_).xx);
                    }
                }
            } else {
                if ((kind_1 == 2u)) {
                    float rx_2 = _e21.z;
                    float ry_2 = _e21.w;
                    if ((rx_2 > 0.0)) {
                        local_54 = (ry_2 > 0.0);
                    } else {
                        local_54 = false;
                    }
                    bool _e88 = local_54;
                    if (_e88) {
                        local_55 = ((rx_2 - rx_2) == 0.0);
                    } else {
                        local_55 = false;
                    }
                    bool _e95 = local_55;
                    if (_e95) {
                        local_56 = ((ry_2 - ry_2) == 0.0);
                    } else {
                        local_56 = false;
                    }
                    bool valid = local_56;
                    if (valid) {
                        float2 d_4 = (q_4 - _e21.xy);
                        if ((rx_2 == ry_2)) {
                            t_4 = (length(d_4) / rx_2);
                        } else {
                            t_4 = length((d_4 / float2(rx_2, ry_2)));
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
                            float2 u_3 = (d_4 / float2(rx_2, ry_2));
                            float _e133 = t_4;
                            float2 g = ((u_3 / (_e133).xx) / float2(rx_2, ry_2));
                            dt_1 = float2(dot(g, _e24.xy), dot(g, _e24.zw));
                        }
                    }
                } else {
                    float2 d_5 = (q_4 - _e21.xy);
                    angle = atan2(d_5.y, d_5.x);
                    if ((d_5.x == 0.0)) {
                        local_59 = (d_5.y == 0.0);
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
                        float len2_1 = dot(d_5, d_5);
                        if ((len2_1 > 0.0)) {
                            local_60 = ((len2_1 - len2_1) == 0.0);
                        } else {
                            local_60 = false;
                        }
                        bool _e180 = local_60;
                        if (_e180) {
                            float scale_2 = (1.0 / (TAU * len2_1));
                            float2 g_1 = float2((-(d_5.y) * scale_2), (d_5.x * scale_2));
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
        request.p = q_4;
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

uint4 layer_texel(int x_5, int y_6)
{
    bool local_61 = (bool)0;
    bool local_62 = (bool)0;
    bool local_63 = (bool)0;

    float4 _e4 = params.work;
    int2 origin_1 = naga_f2i32(_e4.xy);
    float4 _e9 = params.work;
    int2 size_2 = naga_f2i32(_e9.zw);
    int2 at_6 = asint(asuint(int2(x_5, y_6)) - asuint(origin_1));
    if (!((at_6.x < int(0)))) {
        local_61 = (at_6.y < int(0));
    } else {
        local_61 = true;
    }
    bool _e24 = local_61;
    if (!(_e24)) {
        local_62 = (at_6.x >= size_2.x);
    } else {
        local_62 = true;
    }
    bool _e32 = local_62;
    if (!(_e32)) {
        local_63 = (at_6.y >= size_2.y);
    } else {
        local_63 = true;
    }
    bool _e40 = local_63;
    if (_e40) {
        return (0u).xxxx;
    }
    float4 _e45 = layer_tex.Load(int3(at_6, int(0)));
    const uint4 _e46 = bytes(_e45);
    return _e46;
}

Sample ZeroValueSample() {
    return (Sample)0;
}

float brush_coverage(float2 point_)
{
    uint _e4 = params.ids.w;
    if ((_e4 == NONE)) {
        return 1.0;
    }
    uint _e11 = params.ids.w;
    const uint4 _e16 = paint_color(_e11, point_, (0.0).xxxx, false, ZeroValueSample());
    const float4 _e17 = to_unorm(_e16);
    float _e21 = params.opacity.y;
    if (((naga_f2u32(_e21) & LUMINANCE) == 0u)) {
        return _e17.w;
    }
    if ((_e17.w == 0.0)) {
        return 0.0;
    }
    const float _e35 = to_linear1_((_e17.x / _e17.w));
    const float _e41 = to_linear1_((_e17.y / _e17.w));
    const float _e48 = to_linear1_((_e17.z / _e17.w));
    float lum_1 = (((0.2126 * _e35) + (0.7152 * _e41)) + (0.0722 * _e48));
    return (lum_1 * _e17.w);
}

float node_coverage(float2 point_1)
{
    float4 _e3 = params.shape;
    float4 _e6 = params.radii;
    float4 _e9 = params.radii;
    float _e13 = params.opacity.w;
    Shape shape_2 = ConstructShape(_e3, _e6, _e9, _e13);
    uint _e18 = params.ids.y;
    float _e22 = params.opacity.z;
    const float _e25 = clip_coverage(_e18, point_1, shape_2, (_e22 != 0.0));
    const float _e26 = brush_coverage(point_1);
    return (_e25 * _e26);
}

typedef float2 ret_ZeroValuearray8_float2_[8];
ret_ZeroValuearray8_float2_ ZeroValuearray8_float2_() {
    return (float2[8])0;
}

float pixel_area(float2 p_10)
{
    float offsets[4] = (float[4])0;
    bool interior = true;
    int i_10 = int(0);
    bool local_64 = (bool)0;
    float2 points[8] = (float2[8])0;
    int len_1 = int(4);
    int i_11 = int(0);
    float2 next[8] = (float2[8])0;
    int count_2 = (int)0;
    float2 a_5 = (float2)0;
    float da = (float)0;
    int j = (int)0;
    bool local_65 = (bool)0;
    float2 a_6 = (float2)0;
    float area = 0.0;
    int j_1 = int(0);

    bool loop_init_9 = true;
    [loop] while(true) {
        if (!loop_init_9) {
            int _e47 = i_10;
            i_10 = asint(asuint(_e47) + asuint(int(1)));
        }
        loop_init_9 = false;
        int _e6 = i_10;
        if ((_e6 < int(4))) {
        } else {
            break;
        }
        {
            int _e11 = i_10;
            float4 line_ = params.lines[_e11];
            int _e14 = i_10;
            offsets[min(uint(_e14), 3u)] = (((line_.x * p_10.x) + (line_.y * p_10.y)) + line_.z);
            float r_6 = ((abs(line_.x) + abs(line_.y)) * 0.5);
            int _e32 = i_10;
            float _e34 = offsets[min(uint(_e32), 3u)];
            if ((_e34 <= -(r_6))) {
                return 0.0;
            }
            bool _e38 = interior;
            if (_e38) {
                int _e41 = i_10;
                float _e43 = offsets[min(uint(_e41), 3u)];
                local_64 = (_e43 >= r_6);
            } else {
                local_64 = false;
            }
            bool _e46 = local_64;
            interior = _e46;
        }
    }
    bool _e50 = interior;
    if (_e50) {
        return 1.0;
    }
    points[0] = float2(-0.5, -0.5);
    points[1] = float2(0.5, -0.5);
    points[2] = float2(0.5, 0.5);
    points[3] = float2(-0.5, 0.5);
    bool loop_init_10 = true;
    [loop] while(true) {
        if (!loop_init_10) {
            int _e152 = i_11;
            i_11 = asint(asuint(_e152) + asuint(int(1)));
        }
        loop_init_10 = false;
        int _e73 = i_11;
        if ((_e73 < int(4))) {
        } else {
            break;
        }
        {
            int _e78 = i_11;
            float4 _e80 = params.lines[_e78];
            float2 n_2 = _e80.xy;
            int _e82 = i_11;
            float offset = offsets[min(uint(_e82), 3u)];
            next = ZeroValuearray8_float2_();
            count_2 = int(0);
            int _e89 = len_1;
            float2 _e93 = points[min(uint(asint(asuint(_e89) - asuint(int(1)))), 7u)];
            a_5 = _e93;
            float2 _e95 = a_5;
            da = (dot(n_2, _e95) + offset);
            j = int(0);
            bool loop_init_11 = true;
            [loop] while(true) {
                if (!loop_init_11) {
                    int _e143 = j;
                    j = asint(asuint(_e143) + asuint(int(1)));
                }
                loop_init_11 = false;
                int _e101 = j;
                int _e102 = len_1;
                if ((_e101 < _e102)) {
                } else {
                    break;
                }
                {
                    int _e104 = j;
                    float2 b_9 = points[min(uint(_e104), 7u)];
                    float db = (dot(n_2, b_9) + offset);
                    float _e109 = da;
                    if (((_e109 >= 0.0) != (db >= 0.0))) {
                        float _e115 = da;
                        float _e116 = da;
                        float t_7 = (_e115 / (_e116 - db));
                        int _e119 = count_2;
                        float2 _e121 = a_5;
                        float2 _e122 = a_5;
                        next[min(uint(_e119), 7u)] = (_e121 + ((b_9 - _e122) * t_7));
                        int _e126 = count_2;
                        count_2 = asint(asuint(_e126) + asuint(int(1)));
                    }
                    if ((db >= 0.0)) {
                        int _e133 = count_2;
                        local_65 = (_e133 < int(8));
                    } else {
                        local_65 = false;
                    }
                    bool _e137 = local_65;
                    if (_e137) {
                        int _e138 = count_2;
                        next[min(uint(_e138), 7u)] = b_9;
                        int _e140 = count_2;
                        count_2 = asint(asuint(_e140) + asuint(int(1)));
                    }
                    a_5 = b_9;
                    da = db;
                }
            }
            int _e146 = count_2;
            if ((_e146 < int(3))) {
                return 0.0;
            }
            float2 _e150[8] = next;
            points = _e150;
            int _e151 = count_2;
            len_1 = _e151;
        }
    }
    int _e155 = len_1;
    float2 _e159 = points[min(uint(asint(asuint(_e155) - asuint(int(1)))), 7u)];
    a_6 = _e159;
    bool loop_init_12 = true;
    [loop] while(true) {
        if (!loop_init_12) {
            int _e182 = j_1;
            j_1 = asint(asuint(_e182) + asuint(int(1)));
        }
        loop_init_12 = false;
        int _e165 = j_1;
        int _e166 = len_1;
        if ((_e165 < _e166)) {
        } else {
            break;
        }
        {
            int _e168 = j_1;
            float2 b_10 = points[min(uint(_e168), 7u)];
            float _e171 = area;
            float _e173 = a_6.x;
            float _e178 = a_6.y;
            area = ((_e171 + (_e173 * b_10.y)) - (_e178 * b_10.x));
            a_6 = b_10;
        }
    }
    float _e185 = area;
    return clamp((abs(_e185) * 0.5), 0.0, 1.0);
}

Sampled ConstructSampled(uint4 arg0, float arg1) {
    Sampled ret = (Sampled)0;
    ret.color = arg0;
    ret.coverage = arg1;
    return ret;
}

Sampled projected(float2 p_11)
{
    float coverage_1 = -1.0;
    bool local_66 = (bool)0;
    float4 tap[4] = (float4[4])0;
    int n_1 = int(0);
    uint4 c_6 = (uint4)0;

    float _e4 = params.opacity.y;
    uint flags = naga_f2u32(_e4);
    if (((flags & HAS_QUAD) != 0u)) {
        const float _e12 = pixel_area(p_11);
        coverage_1 = _e12;
        float _e13 = coverage_1;
        if ((_e13 == 0.0)) {
            const Sampled sampled_1 = ConstructSampled((0u).xxxx, 0.0);
            return sampled_1;
        }
    }
    float3 h_2 = float3(p_11, 1.0);
    float4 _e24 = params.inverse2_;
    float w_1 = dot(_e24.xyz, h_2);
    if ((w_1 == 0.0)) {
        const Sampled sampled_2 = ConstructSampled((0u).xxxx, 0.0);
        return sampled_2;
    }
    float4 _e35 = params.inverse0_;
    float4 _e40 = params.inverse1_;
    float2 src_1 = (float2(dot(_e35.xyz, h_2), dot(_e40.xyz, h_2)) / (w_1).xx);
    float _e46 = coverage_1;
    if ((_e46 < 0.0)) {
        float a_15 = params.inverse0_.x;
        float b_11 = params.inverse0_.y;
        float d_6 = params.inverse1_.x;
        float e_1 = params.inverse1_.y;
        float g_2 = params.inverse2_.x;
        float i_14 = params.inverse2_.y;
        float4 m_4 = float4(((a_15 - (g_2 * src_1.x)) / w_1), ((d_6 - (g_2 * src_1.y)) / w_1), ((b_11 - (i_14 * src_1.x)) / w_1), ((e_1 - (i_14 * src_1.y)) / w_1));
        float4 _e92 = params.source;
        Shape s_10 = ConstructShape(_e92, (0.0).xxxx, (0.0).xxxx, 0.0);
        const float _e99 = shape_coverage(s_10, src_1, m_4);
        coverage_1 = _e99;
    }
    float _e100 = coverage_1;
    if (!((_e100 > 0.0))) {
        const Sampled sampled_3 = ConstructSampled((0u).xxxx, 0.0);
        return sampled_3;
    }
    float4 _e110 = params.source;
    float4 _e114 = params.source;
    float4 _e118 = params.source;
    float2 at_7 = (clamp(src_1, _e110.xy, (_e114.xy + _e118.zw)) - (0.5).xx);
    float2 f_2 = floor(at_7);
    float2 uv_2 = (at_7 - f_2);
    float4 _e129 = params.work;
    int2 lo_3 = naga_f2i32(_e129.xy);
    float4 _e134 = params.work;
    int2 hi_5 = asint(asuint(asint(asuint(lo_3) + asuint(naga_f2i32(_e134.zw)))) - asuint((int(1)).xx));
    uint _e144 = params.ids.y;
    if (!((_e144 != NONE))) {
        uint _e153 = params.ids.w;
        local_66 = (_e153 != NONE);
    } else {
        local_66 = true;
    }
    bool masked = local_66;
    bool loop_init_13 = true;
    [loop] while(true) {
        if (!loop_init_13) {
            int _e190 = n_1;
            n_1 = asint(asuint(_e190) + asuint(int(1)));
        }
        loop_init_13 = false;
        int _e161 = n_1;
        if ((_e161 < int(4))) {
        } else {
            break;
        }
        {
            int _e165 = n_1;
            int _e168 = n_1;
            int2 at_i = clamp(asint(asuint(naga_f2i32(f_2)) + asuint(int2((_e165 & int(1)), (_e168 >> 1u)))), lo_3, hi_5);
            const uint4 _e176 = layer_texel(at_i.x, at_i.y);
            c_6 = _e176;
            if (masked) {
                uint4 _e178 = c_6;
                const float _e183 = node_coverage((float2(at_i) + (0.5).xx));
                const uint _e184 = byte(_e183);
                const uint4 _e185 = scale_px(_e178, _e184);
                c_6 = _e185;
            }
            int _e186 = n_1;
            uint4 _e188 = c_6;
            const float4 _e189 = to_unorm(_e188);
            tap[min(uint(_e186), 3u)] = _e189;
        }
    }
    float4 _e194 = tap[0];
    float4 _e196 = tap[1];
    float4 _e198 = tap[0];
    float4 top_1 = (_e194 + ((_e196 - _e198) * uv_2.x));
    float4 _e204 = tap[2];
    float4 _e206 = tap[3];
    float4 _e208 = tap[2];
    float4 bottom_2 = (_e204 + ((_e206 - _e208) * uv_2.x));
    const uint4 _e217 = pack_premul((top_1 + ((bottom_2 - top_1) * uv_2.y)));
    float _e218 = coverage_1;
    const Sampled sampled_4 = ConstructSampled(_e217, _e218);
    return sampled_4;
}

float hard_light(float s_7, float d)
{
    if ((s_7 <= 0.5)) {
        return ((2.0 * s_7) * d);
    }
    return (1.0 - ((2.0 * (1.0 - s_7)) * (1.0 - d)));
}

float separable(float s_8, float d_1, uint mode)
{
    float curve = (float)0;

    switch(mode) {
        case 1u: {
            return (s_8 * d_1);
        }
        case 2u: {
            return ((s_8 + d_1) - (s_8 * d_1));
        }
        case 3u: {
            const float _e7 = hard_light(d_1, s_8);
            return _e7;
        }
        case 4u: {
            return min(s_8, d_1);
        }
        case 5u: {
            return max(s_8, d_1);
        }
        case 6u: {
            if ((d_1 == 0.0)) {
                return 0.0;
            }
            if ((s_8 == 1.0)) {
                return 1.0;
            }
            return min((d_1 / (1.0 - s_8)), 1.0);
        }
        case 7u: {
            if ((d_1 == 1.0)) {
                return 1.0;
            }
            if ((s_8 == 0.0)) {
                return 0.0;
            }
            return (1.0 - min(((1.0 - d_1) / s_8), 1.0));
        }
        case 8u: {
            const float _e34 = hard_light(s_8, d_1);
            return _e34;
        }
        case 9u: {
            if ((s_8 <= 0.5)) {
                return (d_1 - (((1.0 - (2.0 * s_8)) * d_1) * (1.0 - d_1)));
            }
            curve = sqrt(d_1);
            if ((d_1 <= 0.25)) {
                curve = (((((16.0 * d_1) - 12.0) * d_1) + 4.0) * d_1);
            }
            float _e62 = curve;
            return (d_1 + (((2.0 * s_8) - 1.0) * (_e62 - d_1)));
        }
        case 10u: {
            return abs((d_1 - s_8));
        }
        case 11u: {
            return ((s_8 + d_1) - ((2.0 * s_8) * d_1));
        }
        default: {
            return s_8;
        }
    }
}

float lum(float3 c_7)
{
    return (((0.3 * c_7.x) + (0.59 * c_7.y)) + (0.11 * c_7.z));
}

float saturation(float3 c_8)
{
    return (max(c_8.x, max(c_8.y, c_8.z)) - min(c_8.x, min(c_8.y, c_8.z)));
}

float3 set_sat(float3 c_9, float value_1)
{
    float lo_4 = min(c_9.x, min(c_9.y, c_9.z));
    const float _e7 = saturation(c_9);
    if ((_e7 > 0.0)) {
        return (((c_9 - (lo_4).xxx) * value_1) / (_e7).xxx);
    }
    return (0.0).xxx;
}

float3 set_lum(float3 c_in, float value_2)
{
    float3 c_10 = (float3)0;

    const float _e2 = lum(c_in);
    float delta_2 = (value_2 - _e2);
    c_10 = (c_in + (delta_2).xxx);
    float _e8 = c_10.x;
    float _e10 = c_10.y;
    float _e12 = c_10.z;
    float lo_5 = min(_e8, min(_e10, _e12));
    float _e16 = c_10.x;
    float _e18 = c_10.y;
    float _e20 = c_10.z;
    float hi_6 = max(_e16, max(_e18, _e20));
    if ((lo_5 < 0.0)) {
        float3 _e26 = c_10;
        c_10 = ((value_2).xxx + (((_e26 - (value_2).xxx) * value_2) / ((value_2 - lo_5)).xxx));
    }
    if ((hi_6 > 1.0)) {
        float3 _e37 = c_10;
        c_10 = ((value_2).xxx + (((_e37 - (value_2).xxx) * (1.0 - value_2)) / ((hi_6 - value_2)).xxx));
    }
    float3 _e47 = c_10;
    return _e47;
}

uint4 blend(uint4 src, uint4 dst_, uint mode_1)
{
    bool local_67 = (bool)0;
    float3 mixed = (float3)0;

    if (!((src.w == 0u))) {
        local_67 = (dst_.w == 0u);
    } else {
        local_67 = true;
    }
    bool _e13 = local_67;
    if (_e13) {
        const uint4 _e17 = scale_px(dst_, (255u - src.w));
        return (src + _e17);
    }
    const float4 _e19 = to_unorm(src);
    const float4 _e20 = to_unorm(dst_);
    float3 s_11 = (_e19.xyz / (_e19.w).xxx);
    float3 d_7 = (_e20.xyz / (_e20.w).xxx);
    if ((mode_1 == 12u)) {
        const float _e32 = saturation(d_7);
        const float3 _e33 = set_sat(s_11, _e32);
        const float _e34 = lum(d_7);
        const float3 _e35 = set_lum(_e33, _e34);
        mixed = _e35;
    } else {
        if ((mode_1 == 13u)) {
            const float _e38 = saturation(s_11);
            const float3 _e39 = set_sat(d_7, _e38);
            const float _e40 = lum(d_7);
            const float3 _e41 = set_lum(_e39, _e40);
            mixed = _e41;
        } else {
            if ((mode_1 == 14u)) {
                const float _e44 = lum(d_7);
                const float3 _e45 = set_lum(s_11, _e44);
                mixed = _e45;
            } else {
                if ((mode_1 == 15u)) {
                    const float _e48 = lum(s_11);
                    const float3 _e49 = set_lum(d_7, _e48);
                    mixed = _e49;
                } else {
                    const float _e52 = separable(s_11.x, d_7.x, mode_1);
                    const float _e55 = separable(s_11.y, d_7.y, mode_1);
                    const float _e58 = separable(s_11.z, d_7.z, mode_1);
                    mixed = float3(_e52, _e55, _e58);
                }
            }
        }
    }
    float both = (_e19.w * _e20.w);
    float3 _e74 = mixed;
    float3 rgb = ((((1.0 - _e20.w) * _e19.xyz) + ((1.0 - _e19.w) * _e20.xyz)) + (both * _e74));
    const uint4 _e85 = pack_premul(float4(rgb, (_e19.w + ((1.0 - _e19.w) * _e20.w))));
    return _e85;
}

float4 vs_main(uint vertex : SV_VertexID) : SV_Position
{
    float2 corner_5 = float2(float((vertex & 1u)), float(((vertex >> 1u) & 1u)));
    float4 _e12 = params.bounds;
    float4 _e16 = params.bounds;
    float2 device = lerp(_e12.xy, _e16.zw, corner_5);
    float2 _e21 = globals.origin;
    float2 _e25 = globals.size;
    float2 ndc = ((((device - _e21) / _e25) * 2.0) - (1.0).xx);
    return float4(ndc.x, -(ndc.y), 0.0, 1.0);
}

float4 fs_main(FragmentInput_fs_main fragmentinput_fs_main) : SV_Target0
{
    float4 position = float4(fragmentinput_fs_main.position_1.xyz, 1.0 / fragmentinput_fs_main.position_1.w);
    Sampled sampled = (Sampled)0;
    float coverage = 0.0;

    float2 _e4 = globals.origin;
    float2 device_1 = (position.xy + _e4);
    int2 pixel_1 = naga_f2i32(floor(device_1));
    float _e12 = params.opacity.y;
    if (((naga_f2u32(_e12) & PROJECTED) != 0u)) {
        const Sampled _e18 = projected(device_1);
        sampled = _e18;
    } else {
        const uint4 _e21 = layer_texel(pixel_1.x, pixel_1.y);
        if (any((_e21 != (0u).xxxx))) {
            const float _e28 = node_coverage(device_1);
            coverage = _e28;
        }
        float _e29 = coverage;
        sampled = ConstructSampled(_e21, _e29);
    }
    Shape none = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
    float _e40 = sampled.coverage;
    float _e44 = params.opacity.x;
    uint _e49 = params.ids.z;
    const float _e51 = clip_coverage(_e49, device_1, none, false);
    const uint _e53 = byte(((_e40 * _e44) * _e51));
    uint4 _e55 = sampled.color;
    const uint4 _e56 = scale_px(_e55, _e53);
    uint _e60 = params.ids.x;
    if ((_e60 == 0u)) {
        const float4 _e63 = to_unorm(_e56);
        return _e63;
    }
    float4 _e67 = params.below;
    float4 _e72 = below_tex.Load(int3(asint(asuint(pixel_1) - asuint(naga_f2i32(_e67.xy))), int(0)));
    const uint4 _e73 = bytes(_e72);
    uint _e77 = params.ids.x;
    const uint4 _e78 = blend(_e56, _e73, _e77);
    const float4 _e79 = to_unorm(_e78);
    return _e79;
}
