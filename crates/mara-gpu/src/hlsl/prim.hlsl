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

struct Corner {
    int i;
    float x;
    float y;
};

struct Edge {
    float distance_;
    int _pad1_0;
    float2 n;
    float curve;
    int _end_pad_0;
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
static const int CURVE_EDGES = int(8);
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
    nointerpolation float4 m_4 : LOC3;
    nointerpolation float4 t_11 : LOC4;
    nointerpolation float4 color_3 : LOC5;
    nointerpolation float4 p_12 : LOC6;
    nointerpolation float4 q_3 : LOC7;
    nointerpolation uint4 ids : LOC8;
    float4 position : SV_Position;
};

struct FragmentInput_fs_main {
    nointerpolation float4 rect_1 : LOC0;
    nointerpolation float4 rx_3 : LOC1;
    nointerpolation float4 ry_3 : LOC2;
    nointerpolation float4 m_5 : LOC3;
    nointerpolation float4 t_12 : LOC4;
    nointerpolation float4 color_4 : LOC5;
    nointerpolation float4 p_13 : LOC6;
    nointerpolation float4 q_4 : LOC7;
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
    uint v_19 = ((a * b) + 128u);
    return ((v_19 + (v_19 >> 8u)) >> 8u);
}

uint4 scale_px(uint4 p, uint a_1)
{
    uint4 v_20 = ((p * a_1) + (128u).xxxx);
    return ((v_20 + (v_20 >> (8u).xxxx)) >> (8u).xxxx);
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

bool same_shape(Shape a_2, Shape b_1)
{
    bool local = (bool)0;
    bool local_1 = (bool)0;
    bool local_2 = (bool)0;

    if (all((a_2.rect == b_1.rect))) {
        local = all((a_2.rx == b_1.rx));
    } else {
        local = false;
    }
    bool _e13 = local;
    if (_e13) {
        local_1 = all((a_2.ry == b_1.ry));
    } else {
        local_1 = false;
    }
    bool _e21 = local_1;
    if (_e21) {
        local_2 = (a_2.smoothness == b_1.smoothness);
    } else {
        local_2 = false;
    }
    bool _e28 = local_2;
    return _e28;
}

bool is_rect(Shape s)
{
    bool local_3 = (bool)0;

    if (!(all((s.rx == (0.0).xxxx)))) {
        local_3 = all((s.ry == (0.0).xxxx));
    } else {
        local_3 = true;
    }
    bool _e15 = local_3;
    return _e15;
}

bool contains_shape(Shape a_3, Shape b_2)
{
    bool local_4 = (bool)0;
    bool local_5 = (bool)0;
    bool local_6 = (bool)0;

    const bool _e2 = same_shape(a_3, b_2);
    if (!(_e2)) {
        const bool _e6 = is_rect(a_3);
        if (_e6) {
            local_5 = all((a_3.rect.xy <= b_2.rect.xy));
        } else {
            local_5 = false;
        }
        bool _e16 = local_5;
        if (_e16) {
            local_6 = all(((a_3.rect.xy + a_3.rect.zw) >= (b_2.rect.xy + b_2.rect.zw)));
        } else {
            local_6 = false;
        }
        bool _e32 = local_6;
        local_4 = _e32;
    } else {
        local_4 = true;
    }
    bool _e34 = local_4;
    return _e34;
}

float half_plane(float distance_, float x, float y)
{
    float half_extent = (float)0;
    float tail = 0.0;
    bool local_7 = (bool)0;
    float twice_product = 0.0;

    float a_7 = max(x, y);
    float b_6 = min(x, y);
    if ((a_7 <= 1.7014117e38)) {
        half_extent = ((a_7 + b_6) * 0.5);
    } else {
        half_extent = ((a_7 * 0.5) + (b_6 * 0.5));
    }
    float _e16 = half_extent;
    float t_13 = (_e16 - abs(distance_));
    if (!((a_7 == 0.0))) {
        local_7 = (t_13 <= 0.0);
    } else {
        local_7 = true;
    }
    bool _e29 = local_7;
    if (_e29) {
        tail = 0.0;
    } else {
        if ((t_13 < b_6)) {
            if ((a_7 <= 1e18)) {
                twice_product = ((2.0 * a_7) * b_6);
            }
            float _e39 = twice_product;
            if ((_e39 >= 1.1754944e-38)) {
                float _e43 = twice_product;
                tail = ((t_13 * t_13) / _e43);
            } else {
                tail = ((0.5 * (t_13 / a_7)) * (t_13 / b_6));
            }
        } else {
            tail = ((t_13 - (b_6 * 0.5)) / a_7);
        }
    }
    if ((distance_ <= 0.0)) {
        float _e56 = tail;
        return (1.0 - _e56);
    }
    float _e59 = tail;
    return _e59;
}

float corner_control(float smoothness)
{
    return (0.5522848 + (0.3567723 * smoothness));
}

float2 corner_sign(int i_2)
{
    bool local_8 = (bool)0;

    if (!((i_2 == int(1)))) {
        local_8 = (i_2 == int(2));
    } else {
        local_8 = true;
    }
    bool _e9 = local_8;
    float sx = (_e9 ? 1.0 : -1.0);
    float sy = ((i_2 >= int(2)) ? 1.0 : -1.0);
    return float2(sx, sy);
}

float cubic_axis(float t, float k)
{
    return ((1.0 + ((((3.0 * k) - 3.0) * t) * t)) + ((((2.0 - (3.0 * k)) * t) * t) * t));
}

float edge_area(float2 a_4, float2 b_3)
{
    float width = (float)0;

    float from_y = clamp(a_4.y, -0.5, 0.5);
    float to_y = clamp(b_3.y, -0.5, 0.5);
    if ((from_y == to_y)) {
        return 0.0;
    }
    float slope_1 = ((b_3.x - a_4.x) / (b_3.y - a_4.y));
    float u_2 = (a_4.x + ((from_y - a_4.y) * slope_1));
    float v_21 = (a_4.x + ((to_y - a_4.y) * slope_1));
    float lo_4 = min(u_2, v_21);
    float hi_6 = max(u_2, v_21);
    width = (clamp(lo_4, -0.5, 0.5) + 0.5);
    if (((hi_6 - lo_4) > 0.0001)) {
        float c_lo = clamp(lo_4, -0.5, 0.5);
        float c_hi = clamp(hi_6, -0.5, 0.5);
        float beyond = max((hi_6 - max(lo_4, 0.5)), 0.0);
        width = ((beyond + ((c_hi - c_lo) * ((0.5 * (c_lo + c_hi)) + 0.5))) / (hi_6 - lo_4));
    }
    float _e62 = width;
    return ((to_y - from_y) * _e62);
}

float turned_coverage(Shape s_1, float2 p_2, float4 m)
{
    bool local_9 = (bool)0;
    float2 last = (float2)0;
    float area = 0.0;
    int i_3 = int(0);
    float2 a_5 = (float2)0;
    float2 b_4 = (float2)0;
    int edges = (int)0;
    int final_point = (int)0;
    float4 t_1 = (float4)0;
    float step_ = (float)0;
    int n = (int)0;
    int n_1 = (int)0;
    float2 unit = (float2)0;
    bool local_10 = (bool)0;

    float2 half_ = (0.5 * float2((abs(m.x) + abs(m.z)), (abs(m.y) + abs(m.w))));
    float2 low = (s_1.rect.xy - p_2);
    float2 high = (low + s_1.rect.zw);
    float4 outside_1 = float4(low.y, -(high.x), -(high.y), low.x);
    if (any((outside_1 >= half_.yxyx))) {
        return 0.0;
    }
    bool4 cut_1 = (outside_1 > -(half_.yxyx));
    bool4 round_ = ((s_1.rx > (0.0).xxxx) & (s_1.ry > (0.0).xxxx));
    float4 x_6 = (outside_1.wyyw + s_1.rx);
    float4 y_6 = (outside_1.xxzz + s_1.ry);
    float4 limit = (((s_1.rx * s_1.rx) * s_1.ry) * s_1.ry);
    if ((s_1.smoothness == 0.0)) {
        float4 ix = (max((x_6 - (half_.x).xxxx), (0.0).xxxx) * s_1.ry);
        float4 iy = (max((y_6 - (half_.y).xxxx), (0.0).xxxx) * s_1.rx);
        if (any((round_ & (((ix * ix) + (iy * iy)) > (limit * 1.00001))))) {
            return 0.0;
        }
    }
    float4 ox = max((x_6 + (half_.x).xxxx), (0.0).xxxx);
    float4 oy = max((y_6 + (half_.y).xxxx), (0.0).xxxx);
    bool4 within = ((round_ & (ox > (0.0).xxxx)) & (oy > (0.0).xxxx));
    bool4 curved = (within & (((((ox * ox) * s_1.ry) * s_1.ry) + (((oy * oy) * s_1.rx) * s_1.rx)) > limit));
    if (!(any(curved))) {
        float4 sides_1 = (cut_1 ? (1.0).xxxx : (0.0).xxxx);
        float count_5 = dot(sides_1, (1.0).xxxx);
        if ((count_5 == 0.0)) {
            return 1.0;
        }
        if ((count_5 == 1.0)) {
            if (!(cut_1.x)) {
                local_9 = cut_1.z;
            } else {
                local_9 = true;
            }
            bool _e142 = local_9;
            float2 across = abs((_e142 ? m.yw : m.xz));
            const float _e148 = half_plane(dot(sides_1, outside_1), across.x, across.y);
            return _e148;
        }
    }
    float det = ((m.x * m.w) - (m.y * m.z));
    if ((det == 0.0)) {
        return 0.0;
    }
    float2 to_x = (float2(m.w, -(m.z)) / (det).xx);
    float2 to_y_1 = (float2(-(m.y), m.x) / (det).xx);
    const float _e172 = corner_control(s_1.smoothness);
    float2 start = float2(low.x, (high.y - (round_.w ? s_1.ry.w : 0.0)));
    last = float2(dot(to_x, start), dot(to_y_1, start));
    bool loop_init = true;
    [loop] while(true) {
        if (!loop_init) {
            int _e455 = i_3;
            i_3 = asint(asuint(_e455) + asuint(int(1)));
        }
        loop_init = false;
        int _e190 = i_3;
        if ((_e190 < int(4))) {
        } else {
            break;
        }
        {
            int _e193 = i_3;
            const float2 _e194 = corner_sign(_e193);
            int _e198 = i_3;
            int _e201 = i_3;
            int _e204 = i_3;
            float2 r_3 = (round_[min(uint(_e204), 3u)] ? float2(s_1.rx[min(uint(_e198), 3u)], s_1.ry[min(uint(_e201), 3u)]) : (0.0).xx);
            float2 center_ = (((_e194 > (0.0).xx) ? high : low) - (_e194 * r_3));
            a_5 = float2(1.0, 0.0);
            b_4 = float2(0.0, 1.0);
            edges = int(0);
            final_point = int(0);
            int _e225 = i_3;
            if (round_[min(uint(_e225), 3u)]) {
                final_point = int(1);
            }
            int _e228 = i_3;
            if (within[min(uint(_e228), 3u)]) {
                int _e230 = i_3;
                int _e232 = i_3;
                float2 at_6 = float2(x_6[min(uint(_e230), 3u)], y_6[min(uint(_e232), 3u)]);
                float2 lo_5 = clamp(((at_6 - (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
                float2 hi_7 = clamp(((at_6 + (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
                if ((s_1.smoothness == 0.0)) {
                    float2 lo_other = sqrt((((1.0).xx - lo_5) * ((1.0).xx + lo_5))).yx;
                    float2 hi_other = sqrt((((1.0).xx - hi_7) * ((1.0).xx + hi_7))).yx;
                    a_5 = float2(min(hi_7.x, lo_other.x), max(lo_5.y, hi_other.y));
                    b_4 = float2(max(lo_5.x, hi_other.x), min(hi_7.y, lo_other.y));
                    float _e289 = b_4.y;
                    float _e291 = a_5.y;
                    if ((_e289 > _e291)) {
                        edges = CURVE_EDGES;
                    } else {
                        float2 _e294 = a_5;
                        b_4 = _e294;
                    }
                } else {
                    float4 goal = float4(hi_7.x, lo_5.y, lo_5.x, hi_7.y);
                    t_1 = (0.5).xxxx;
                    step_ = 0.25;
                    n = int(0);
                    bool loop_init_1 = true;
                    [loop] while(true) {
                        if (!loop_init_1) {
                            int _e341 = n;
                            n = asint(asuint(_e341) + asuint(int(1)));
                        }
                        loop_init_1 = false;
                        int _e307 = n;
                        if ((_e307 < int(14))) {
                        } else {
                            break;
                        }
                        {
                            float4 _e320 = t_1;
                            float4 _e324 = t_1;
                            float4 _e326 = t_1;
                            float4 value_1 = ((1.0).xxxx + ((((((3.0 * _e172) - 3.0)).xxxx + ((2.0 - (3.0 * _e172)) * _e320)) * _e324) * _e326));
                            float4 _e329 = t_1;
                            float _e330 = step_;
                            float _e333 = step_;
                            t_1 = (_e329 + ((value_1 > goal) ? (_e333).xxxx : (-(_e330)).xxxx));
                            float _e338 = step_;
                            step_ = (_e338 * 0.5);
                        }
                    }
                    float _e345 = t_1.x;
                    float _e347 = t_1.y;
                    a_5 = float2(max(_e345, (1.0 - _e347)), 0.0);
                    float _e354 = t_1.z;
                    float _e356 = t_1.w;
                    b_4 = float2(min(_e354, (1.0 - _e356)), 0.0);
                    float _e363 = b_4.x;
                    float _e365 = a_5.x;
                    if ((_e363 > _e365)) {
                        edges = CURVE_EDGES;
                    } else {
                        float2 _e368 = a_5;
                        b_4 = _e368;
                    }
                }
                int _e369 = edges;
                final_point = asint(asuint(_e369) + asuint(int(2)));
            }
            float2 _e372 = b_4;
            float2 _e373 = a_5;
            float2 chord = ((_e372 - _e373) / (8.0).xx);
            float swell = (1.0 + (dot(chord, chord) / 12.0));
            n_1 = int(0);
            bool loop_init_2 = true;
            [loop] while(true) {
                if (!loop_init_2) {
                    int _e452 = n_1;
                    n_1 = asint(asuint(_e452) + asuint(int(1)));
                }
                loop_init_2 = false;
                int _e385 = n_1;
                int _e386 = final_point;
                if ((_e385 <= _e386)) {
                } else {
                    break;
                }
                {
                    int _e388 = n_1;
                    int _e389 = final_point;
                    int _e390 = n_1;
                    int _e392 = i_3;
                    int at_7 = (((_e392 & int(1)) == int(1)) ? asint(asuint(_e389) - asuint(_e390)) : _e388);
                    unit = float2(1.0, 0.0);
                    if ((at_7 > int(0))) {
                        int _e406 = final_point;
                        local_10 = (at_7 == _e406);
                    } else {
                        local_10 = false;
                    }
                    bool _e409 = local_10;
                    if (_e409) {
                        unit = float2(0.0, 1.0);
                    } else {
                        if ((at_7 > int(0))) {
                            float2 _e415 = a_5;
                            float2 _e416 = b_4;
                            int _e420 = edges;
                            unit = lerp(_e415, _e416, (float(asint(asuint(at_7) - asuint(int(1)))) / float(max(_e420, int(1)))));
                            if ((s_1.smoothness == 0.0)) {
                                float2 _e429 = unit;
                                unit = (normalize(_e429) * swell);
                            } else {
                                float _e433 = unit.x;
                                const float _e434 = cubic_axis(_e433, _e172);
                                float _e436 = unit.x;
                                const float _e439 = cubic_axis((1.0 - _e436), _e172);
                                unit = float2(_e434, _e439);
                            }
                        }
                    }
                    float2 _e442 = unit;
                    float2 local_90 = (center_ + ((_e194 * r_3) * _e442));
                    float2 next = float2(dot(to_x, local_90), dot(to_y_1, local_90));
                    float _e448 = area;
                    float2 _e449 = last;
                    const float _e450 = edge_area(_e449, next);
                    area = (_e448 + _e450);
                    last = next;
                }
            }
        }
    }
    float _e458 = area;
    return clamp(abs(_e458), 0.0, 1.0);
}

float overlap(float p_3, float width_1, float lo, float hi)
{
    float half_1 = (width_1 * 0.5);
    return (max((min((p_3 + half_1), hi) - max((p_3 - half_1), lo)), 0.0) / width_1);
}

float corner_cut(float2 lo_1, float2 hi_1, float r)
{
    bool local_11 = (bool)0;

    float2 a_8 = clamp(lo_1, (0.0).xx, (r).xx);
    float2 b_7 = clamp(hi_1, (0.0).xx, (r).xx);
    if (!((b_7.x <= a_8.x))) {
        local_11 = (b_7.y <= a_8.y);
    } else {
        local_11 = true;
    }
    bool _e21 = local_11;
    if (_e21) {
        return 0.0;
    }
    float from_x = clamp(sqrt(max(((r - b_7.y) * (r + b_7.y)), 0.0)), a_8.x, b_7.x);
    float to_x_1 = clamp(sqrt(max(((r - a_8.y) * (r + a_8.y)), 0.0)), a_8.x, b_7.x);
    float y_from = sqrt(max(((r - from_x) * (r + from_x)), 0.0));
    float y_to = sqrt(max(((r - to_x_1) * (r + to_x_1)), 0.0));
    float chord_1 = length(float2((to_x_1 - from_x), (y_to - y_from)));
    float angle_1 = (2.0 * asin(min((chord_1 / (2.0 * r)), 1.0)));
    float square = (angle_1 * angle_1);
    float segment = (((((0.5 * r) * r) * angle_1) * square) * ((0.16666667 - (square / 120.0)) + ((square * square) / 5040.0)));
    float between = (((to_x_1 - from_x) * (b_7.y - (0.5 * (y_from + y_to)))) - segment);
    return (max(between, 0.0) + ((b_7.x - to_x_1) * (b_7.y - a_8.y)));
}

Corner ConstructCorner(int arg0, float arg1, float arg2) {
    Corner ret = (Corner)0;
    ret.i = arg0;
    ret.x = arg1;
    ret.y = arg2;
    return ret;
}

Corner corner_of(Shape s_2, float2 p_4)
{
    bool local_12 = (bool)0;
    bool local_13 = (bool)0;
    bool local_14 = (bool)0;
    bool local_15 = (bool)0;
    bool local_16 = (bool)0;
    bool local_17 = (bool)0;
    bool local_18 = (bool)0;
    bool local_19 = (bool)0;

    float l_3 = (p_4.x - s_2.rect.x);
    float t_14 = (p_4.y - s_2.rect.y);
    float r_4 = ((s_2.rect.x + s_2.rect.z) - p_4.x);
    float b_8 = ((s_2.rect.y + s_2.rect.w) - p_4.y);
    if ((l_3 < s_2.rx.x)) {
        local_12 = (t_14 < s_2.ry.x);
    } else {
        local_12 = false;
    }
    bool _e33 = local_12;
    if (_e33) {
        local_13 = ((s_2.rx.x * s_2.ry.x) > 0.0);
    } else {
        local_13 = false;
    }
    bool _e44 = local_13;
    if (_e44) {
        const Corner corner_1 = ConstructCorner(int(0), (s_2.rx.x - l_3), (s_2.ry.x - t_14));
        return corner_1;
    }
    if ((r_4 < s_2.rx.y)) {
        local_14 = (t_14 < s_2.ry.y);
    } else {
        local_14 = false;
    }
    bool _e62 = local_14;
    if (_e62) {
        local_15 = ((s_2.rx.y * s_2.ry.y) > 0.0);
    } else {
        local_15 = false;
    }
    bool _e73 = local_15;
    if (_e73) {
        const Corner corner_2 = ConstructCorner(int(1), (s_2.rx.y - r_4), (s_2.ry.y - t_14));
        return corner_2;
    }
    if ((r_4 < s_2.rx.z)) {
        local_16 = (b_8 < s_2.ry.z);
    } else {
        local_16 = false;
    }
    bool _e91 = local_16;
    if (_e91) {
        local_17 = ((s_2.rx.z * s_2.ry.z) > 0.0);
    } else {
        local_17 = false;
    }
    bool _e102 = local_17;
    if (_e102) {
        const Corner corner_3 = ConstructCorner(int(2), (s_2.rx.z - r_4), (s_2.ry.z - b_8));
        return corner_3;
    }
    if ((l_3 < s_2.rx.w)) {
        local_18 = (b_8 < s_2.ry.w);
    } else {
        local_18 = false;
    }
    bool _e120 = local_18;
    if (_e120) {
        local_19 = ((s_2.rx.w * s_2.ry.w) > 0.0);
    } else {
        local_19 = false;
    }
    bool _e131 = local_19;
    if (_e131) {
        const Corner corner_4 = ConstructCorner(int(3), (s_2.rx.w - l_3), (s_2.ry.w - b_8));
        return corner_4;
    }
    const Corner corner_5 = ConstructCorner(int(-1), 0.0, 0.0);
    return corner_5;
}

float edge_coverage(Edge e, float4 m_1)
{
    bool local_20 = (bool)0;

    float x_7 = abs(((e.n.x * m_1.x) + (e.n.y * m_1.y)));
    float y_7 = abs(((e.n.x * m_1.z) + (e.n.y * m_1.w)));
    const float _e23 = half_plane(e.distance_, x_7, y_7);
    if (!((_e23 <= 0.0))) {
        local_20 = (_e23 >= 1.0);
    } else {
        local_20 = true;
    }
    bool _e32 = local_20;
    if (_e32) {
        return _e23;
    }
    float scale_1 = max(x_7, y_7);
    float chord_2 = (length(float2(x_7, y_7)) / max(scale_1, 1e-6));
    float bend = (e.curve * length(m_1.xy));
    return max((_e23 - ((((min(bend, 1.0) * chord_2) * chord_2) * chord_2) / 24.0)), 0.0);
}

float cubic_tangent(float t_2, float k_1)
{
    return (t_2 * (((6.0 * k_1) - 6.0) + ((6.0 - (9.0 * k_1)) * t_2)));
}

Edge ConstructEdge(float arg0, float2 arg1, float arg2) {
    Edge ret = (Edge)0;
    ret.distance_ = arg0;
    ret.n = arg1;
    ret.curve = arg2;
    return ret;
}

Edge corner_edge(Shape s_3, Corner c)
{
    float t_3 = 0.5;
    int i_4 = int(0);

    float rx_4 = s_3.rx[min(uint(c.i), 3u)];
    float ry_4 = s_3.ry[min(uint(c.i), 3u)];
    const float2 _e9 = corner_sign(c.i);
    float x_8 = c.x;
    float y_8 = c.y;
    float u_3 = (x_8 / rx_4);
    float v_22 = (y_8 / ry_4);
    const float _e15 = corner_control(s_3.smoothness);
    float sum_2 = (u_3 + v_22);
    if ((sum_2 > 0.0)) {
        t_3 = (v_22 / sum_2);
    }
    bool loop_init_3 = true;
    [loop] while(true) {
        if (!loop_init_3) {
            int _e54 = i_4;
            i_4 = asint(asuint(_e54) + asuint(int(1)));
        }
        loop_init_3 = false;
        int _e24 = i_4;
        if ((_e24 < int(5))) {
        } else {
            break;
        }
        {
            float _e27 = t_3;
            const float _e30 = cubic_axis((1.0 - _e27), _e15);
            float _e32 = t_3;
            const float _e33 = cubic_axis(_e32, _e15);
            float f = ((_e30 * u_3) - (_e33 * v_22));
            float _e36 = t_3;
            const float _e39 = cubic_tangent((1.0 - _e36), _e15);
            float _e42 = t_3;
            const float _e43 = cubic_tangent(_e42, _e15);
            float derivative = ((-(_e39) * u_3) - (_e43 * v_22));
            if ((derivative == 0.0)) {
                break;
            }
            float _e48 = t_3;
            t_3 = clamp((_e48 - (f / derivative)), 0.0, 1.0);
        }
    }
    float _e57 = t_3;
    const float _e58 = cubic_tangent(_e57, _e15);
    float dx = (-(_e58) * rx_4);
    float _e61 = t_3;
    const float _e64 = cubic_tangent((1.0 - _e61), _e15);
    float dy_1 = (-(_e64) * ry_4);
    float len_1 = max(sqrt(((dx * dx) + (dy_1 * dy_1))), 1.1754944e-38);
    float nx = (dy_1 / len_1);
    float ny = (dx / len_1);
    float _e75 = t_3;
    const float _e76 = cubic_axis(_e75, _e15);
    float _e80 = t_3;
    const float _e83 = cubic_axis((1.0 - _e80), _e15);
    float d = (((x_8 - (_e76 * rx_4)) * nx) + ((y_8 - (_e83 * ry_4)) * ny));
    float _e98 = t_3;
    float second_1 = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * _e98));
    float _e111 = t_3;
    float other_1 = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * (1.0 - _e111)));
    float _e118 = t_3;
    const float _e121 = cubic_tangent((1.0 - _e118), _e15);
    float cross_ = (((dx * other_1) * ry_4) + (((_e121 * ry_4) * second_1) * rx_4));
    float volume = max(((len_1 * len_1) * len_1), 1.1754944e-38);
    const Edge edge_2 = ConstructEdge(d, float2((_e9.x * nx), (_e9.y * ny)), (abs(cross_) / volume));
    return edge_2;
}

Edge shape_edge(Shape s_4, float2 p_5)
{
    Edge edge = (Edge)0;

    const Corner _e2 = corner_of(s_4, p_5);
    if ((_e2.i >= int(0))) {
        const Edge _e6 = corner_edge(s_4, _e2);
        const Edge edge_3 = _e6;
        return edge_3;
    }
    edge = ConstructEdge((s_4.rect.y - p_5.y), float2(0.0, -1.0), 0.0);
    float right = (p_5.x - (s_4.rect.x + s_4.rect.z));
    float _e25 = edge.distance_;
    if ((right > _e25)) {
        edge = ConstructEdge(right, float2(1.0, 0.0), 0.0);
    }
    float bottom = (p_5.y - (s_4.rect.y + s_4.rect.w));
    float _e40 = edge.distance_;
    if ((bottom > _e40)) {
        edge = ConstructEdge(bottom, float2(0.0, 1.0), 0.0);
    }
    float left = (s_4.rect.x - p_5.x);
    float _e52 = edge.distance_;
    if ((left > _e52)) {
        edge = ConstructEdge(left, float2(-1.0, 0.0), 0.0);
    }
    Edge _e59 = edge;
    const Edge edge_4 = _e59;
    return edge_4;
}

float shape_coverage(Shape s_5, float2 p_6, float4 m_2)
{
    bool local_21 = (bool)0;
    bool local_22 = (bool)0;
    bool local_23 = (bool)0;
    bool local_24 = (bool)0;
    float cut = 0.0;
    int i_5 = int(0);

    if ((s_5.rect.z > 0.0)) {
        local_21 = (s_5.rect.w > 0.0);
    } else {
        local_21 = false;
    }
    bool _e14 = local_21;
    if (!(_e14)) {
        return 0.0;
    }
    if (!((m_2.y != 0.0))) {
        local_22 = (m_2.z != 0.0);
    } else {
        local_22 = true;
    }
    bool _e27 = local_22;
    if (_e27) {
        const float _e28 = turned_coverage(s_5, p_6, m_2);
        return _e28;
    }
    if (!((m_2.x == 0.0))) {
        local_23 = (m_2.w == 0.0);
    } else {
        local_23 = true;
    }
    bool _e39 = local_23;
    if (_e39) {
        return 0.0;
    }
    const float _e51 = overlap(p_6.x, abs(m_2.x), s_5.rect.x, (s_5.rect.x + s_5.rect.z));
    const float _e62 = overlap(p_6.y, abs(m_2.w), s_5.rect.y, (s_5.rect.y + s_5.rect.w));
    float limit_1 = (_e51 * _e62);
    if (!((limit_1 == 0.0))) {
        const bool _e69 = is_rect(s_5);
        local_24 = _e69;
    } else {
        local_24 = true;
    }
    bool _e71 = local_24;
    if (_e71) {
        return limit_1;
    }
    if ((s_5.smoothness == 0.0)) {
        float2 half_2 = (0.5 * abs(m_2.xw));
        float2 low_1 = (p_6 - s_5.rect.xy);
        float2 high_1 = (s_5.rect.zw - low_1);
        float4 x_9 = (s_5.rx - float4(low_1.x, high_1.x, high_1.x, low_1.x));
        float4 y_9 = (s_5.ry - float4(low_1.y, low_1.y, high_1.y, high_1.y));
        float4 far_x = (max((x_9 + (half_2.x).xxxx), (0.0).xxxx) * s_5.ry);
        float4 far_y = (max((y_9 + (half_2.y).xxxx), (0.0).xxxx) * s_5.rx);
        float4 edge_5 = (s_5.rx * s_5.ry);
        bool4 crossed = (((far_x > (0.0).xxxx) & (far_y > (0.0).xxxx)) & (((far_x * far_x) + (far_y * far_y)) > (edge_5 * edge_5)));
        if (!(any(crossed))) {
            return limit_1;
        }
        bool loop_init_4 = true;
        [loop] while(true) {
            if (!loop_init_4) {
                int _e168 = i_5;
                i_5 = asint(asuint(_e168) + asuint(int(1)));
            }
            loop_init_4 = false;
            int _e137 = i_5;
            if ((_e137 < int(4))) {
            } else {
                break;
            }
            {
                int _e140 = i_5;
                if (crossed[min(uint(_e140), 3u)]) {
                    int _e143 = i_5;
                    int _e146 = i_5;
                    float2 stretch = float2(1.0, (s_5.rx[min(uint(_e143), 3u)] / s_5.ry[min(uint(_e146), 3u)]));
                    int _e151 = i_5;
                    int _e153 = i_5;
                    float2 at_8 = float2(x_9[min(uint(_e151), 3u)], y_9[min(uint(_e153), 3u)]);
                    float _e156 = cut;
                    int _e162 = i_5;
                    const float _e164 = corner_cut(((at_8 - half_2) * stretch), ((at_8 + half_2) * stretch), s_5.rx[min(uint(_e162), 3u)]);
                    cut = (_e156 + (_e164 / stretch.y));
                }
            }
        }
        float pixel_area = max(((4.0 * half_2.x) * half_2.y), 1.1754944e-38);
        float _e178 = cut;
        return clamp((limit_1 - (_e178 / pixel_area)), 0.0, 1.0);
    }
    const Corner _e184 = corner_of(s_5, p_6);
    if ((_e184.i < int(0))) {
        return limit_1;
    }
    const Edge _e188 = shape_edge(s_5, p_6);
    const float _e189 = edge_coverage(_e188, m_2);
    return min(_e189, limit_1);
}

Shape ConstructShape(float4 arg0, float4 arg1, float4 arg2, float arg3) {
    Shape ret = (Shape)0;
    ret.rect = arg0;
    ret.rx = arg1;
    ret.ry = arg2;
    ret.smoothness = arg3;
    return ret;
}

int2 naga_f2i32(float2 value) {
    return int2(clamp(value, -2147483600.0, 2147483500.0));
}

float clip_coverage(uint head_index, float2 p_7, Shape drawn, bool has_drawn)
{
    float factor = 1.0;
    Shape held = (Shape)0;
    bool holding = (bool)0;
    uint i_6 = (uint)0;
    int n_2 = int(0);
    Shape own = (Shape)0;
    Shape limits = (Shape)0;
    Shape edge_1 = (Shape)0;
    bool has_edge = (bool)0;
    bool local_25 = (bool)0;
    bool local_26 = (bool)0;
    int relation = (int)0;
    bool local_27 = (bool)0;
    float2 areas = (float2)0;
    int k_2 = (int)0;
    Shape shape = (Shape)0;
    bool local_28 = (bool)0;
    bool needed = (bool)0;
    float c_1 = (float)0;
    bool local_29 = (bool)0;
    bool local_30 = (bool)0;
    bool local_31 = (bool)0;
    bool local_32 = (bool)0;
    float share = (float)0;
    bool local_33 = (bool)0;
    bool local_34 = (bool)0;

    held = drawn;
    holding = has_drawn;
    i_6 = head_index;
    bool loop_init_5 = true;
    [loop] while(true) {
        if (!loop_init_5) {
            int _e290 = n_2;
            n_2 = asint(asuint(_e290) + asuint(int(1)));
        }
        loop_init_5 = false;
        int _e11 = n_2;
        if ((_e11 < int(16))) {
        } else {
            break;
        }
        {
            uint _e14 = i_6;
            if ((_e14 == NONE)) {
                break;
            }
            uint _e17 = i_6;
            const float4 _e18 = data(_e17);
            uint kind_3 = naga_f2u32(_e18.x);
            bool bounded = (_e18.z != 0.0);
            own = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if ((kind_3 == 1u)) {
                uint _e35 = i_6;
                const float4 _e38 = data((_e35 + 1u));
                uint _e39 = i_6;
                const float4 _e42 = data((_e39 + 2u));
                uint _e43 = i_6;
                const float4 _e46 = data((_e43 + 3u));
                own = ConstructShape(_e38, _e42, _e46, _e18.w);
            }
            limits = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if (bounded) {
                uint _e59 = i_6;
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
                    local_25 = _e75;
                } else {
                    local_25 = true;
                }
                bool _e77 = local_25;
                has_edge = _e77;
            } else {
                if ((kind_3 == 0u)) {
                    local_26 = bounded;
                } else {
                    local_26 = false;
                }
                bool _e83 = local_26;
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
                local_27 = _e91;
            } else {
                local_27 = false;
            }
            bool _e93 = local_27;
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
            bool loop_init_6 = true;
            [loop] while(true) {
                if (!loop_init_6) {
                    int _e159 = k_2;
                    k_2 = asint(asuint(_e159) + asuint(int(1)));
                }
                loop_init_6 = false;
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
                        local_28 = (_e117 != int(1));
                    } else {
                        local_28 = false;
                    }
                    bool _e121 = local_28;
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
                        Shape at_9 = ConstructShape(float4(0.0, 0.0, _e132.zw), _e138, _e140, _e142);
                        float4 _e145 = shape.rect;
                        const float _e153 = shape_coverage(at_9, (p_7 - _e145.xy), float4(1.0, 0.0, 0.0, 1.0));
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
                    uint _e170 = i_6;
                    const float4 _e173 = data((_e170 + 1u));
                    float2 q_5 = floor(p_7);
                    c_1 = 0.0;
                    if ((q_5.x >= _e173.x)) {
                        local_29 = (q_5.y >= _e173.y);
                    } else {
                        local_29 = false;
                    }
                    bool _e185 = local_29;
                    if (_e185) {
                        local_30 = (q_5.x < _e173.z);
                    } else {
                        local_30 = false;
                    }
                    bool _e192 = local_30;
                    if (_e192) {
                        local_31 = (q_5.y < _e173.w);
                    } else {
                        local_31 = false;
                    }
                    bool _e199 = local_31;
                    if (_e199) {
                        uint _e200 = i_6;
                        const float4 _e203 = data((_e200 + 2u));
                        int2 uv_2 = naga_f2i32((q_5 + _e203.xy));
                        float4 _e209 = mask_atlas.Load(int3(uv_2, int(0)));
                        c_1 = _e209.x;
                    }
                } else {
                    if ((kind_3 == 3u)) {
                        c_1 = 0.0;
                    }
                }
                if (bounded) {
                    float4 b_9 = limits.rect;
                    const float _e222 = overlap((p_7.x - b_9.x), 1.0, 0.0, b_9.z);
                    const float _e229 = overlap((p_7.y - b_9.y), 1.0, 0.0, b_9.w);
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
                        local_32 = _e243;
                    } else {
                        local_32 = false;
                    }
                    bool _e245 = local_32;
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
                            local_33 = (a_9 < 1.0);
                        } else {
                            local_33 = false;
                        }
                        bool _e266 = local_33;
                        if (_e266) {
                            float _e269 = c_1;
                            local_34 = (_e269 < 1.0);
                        } else {
                            local_34 = false;
                        }
                        bool _e273 = local_34;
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
            i_6 = _e289;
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

int image_texel(int i_7, float lo_2, float hi_2, int len, uint extend)
{
    int k_3 = (int)0;
    int k_4 = (int)0;

    int low_2 = naga_f2i32(max(floor(lo_2), 0.0));
    int high_2 = max(asint(asuint(min(naga_f2i32(ceil(hi_2)), len)) - asuint(int(1))), low_2);
    int count_6 = asint(asuint(asint(asuint(high_2) - asuint(low_2))) + asuint(int(1)));
    if ((extend == 1u)) {
        k_3 = naga_mod(asint(asuint(i_7) - asuint(low_2)), count_6);
        int _e23 = k_3;
        if ((_e23 < int(0))) {
            int _e26 = k_3;
            k_3 = asint(asuint(_e26) + asuint(count_6));
        }
        int _e28 = k_3;
        return asint(asuint(_e28) + asuint(low_2));
    }
    if ((extend == 2u)) {
        k_4 = naga_mod(asint(asuint(i_7) - asuint(low_2)), asint(asuint(int(2)) * asuint(count_6)));
        int _e37 = k_4;
        if ((_e37 < int(0))) {
            int _e40 = k_4;
            k_4 = asint(asuint(_e40) + asuint(asint(asuint(int(2)) * asuint(count_6))));
        }
        int _e44 = k_4;
        int _e47 = k_4;
        return asint(asuint(low_2) + asuint(min(_e44, asint(asuint(asint(asuint(asint(asuint(int(2)) * asuint(count_6))) - asuint(_e47))) - asuint(int(1))))));
    }
    return clamp(i_7, low_2, high_2);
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
    bool loop_init_7 = true;
    [loop] while(true) {
        if (!loop_init_7) {
            uint _e35 = k_5;
            k_5 = (_e35 + 1u);
        }
        loop_init_7 = false;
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

float4 image_bilinear(Level l_1, float2 p_8, uint2 extend_2)
{
    float2 q_6 = (p_8 - (0.5).xx);
    float2 f_1 = floor(q_6);
    float2 uv_3 = (q_6 - f_1);
    int2 i_15 = naga_f2i32(clamp(f_1, (-100000000.0).xx, (100000000.0).xx));
    const float4 _e16 = image_fetch(l_1, i_15.x, i_15.y, extend_2);
    const float4 _e21 = image_fetch(l_1, asint(asuint(i_15.x) + asuint(int(1))), i_15.y, extend_2);
    const float4 _e26 = image_fetch(l_1, i_15.x, asint(asuint(i_15.y) + asuint(int(1))), extend_2);
    const float4 _e33 = image_fetch(l_1, asint(asuint(i_15.x) + asuint(int(1))), asint(asuint(i_15.y) + asuint(int(1))), extend_2);
    float4 top = (_e16 + ((_e21 - _e16) * uv_3.x));
    float4 bottom_1 = (_e26 + ((_e33 - _e26) * uv_3.x));
    return (top + ((bottom_1 - top) * uv_3.y));
}

uint4 image_sample(Sample r_1)
{
    float2 p_14 = r_1.p;
    int2 size_1 = r_1.size;
    float4 source_1 = r_1.source;
    uint2 extend_4 = r_1.extend;
    if (r_1.nearest) {
        const Level _e8 = image_level(r_1.offset, size_1, source_1, 0u);
        int2 i_16 = naga_f2i32(clamp(floor(p_14), (-100000000.0).xx, (100000000.0).xx));
        const float4 _e18 = image_fetch(_e8, i_16.x, i_16.y, extend_4);
        const uint4 _e19 = bytes(_e18);
        return _e19;
    }
    float level_2 = min(r_1.lod, float(r_1.levels));
    uint low_3 = naga_f2u32(level_2);
    float fraction = (level_2 - float(low_3));
    const Level _e28 = image_level(r_1.offset, size_1, source_1, low_3);
    const float4 _e34 = image_bilinear(_e28, (p_14 / (float((1u << low_3))).xx), extend_4);
    if ((fraction == 0.0)) {
        const uint4 _e37 = pack_premul(_e34);
        return _e37;
    }
    const Level _e41 = image_level(r_1.offset, size_1, source_1, (low_3 + 1u));
    const float4 _e47 = image_bilinear(_e41, (p_14 / (float((2u << low_3))).xx), extend_4);
    const uint4 _e51 = pack_premul((_e34 + ((_e47 - _e34) * fraction)));
    return _e51;
}

float bayer(int x_2, int y_3)
{
    uint v_5 = 0u;
    uint i_8 = 0u;

    uint ux = uint((x_2 & int(7)));
    uint uy = uint((y_3 & int(7)));
    uint xy = (ux ^ uy);
    bool loop_init_8 = true;
    [loop] while(true) {
        if (!loop_init_8) {
            uint _e40 = i_8;
            i_8 = (_e40 + 1u);
        }
        loop_init_8 = false;
        uint _e13 = i_8;
        if ((_e13 < 3u)) {
        } else {
            break;
        }
        {
            uint _e16 = v_5;
            uint _e17 = i_8;
            uint _e23 = i_8;
            v_5 = (_e16 | (((xy >> _e17) & 1u) << (5u - (2u * _e23))));
            uint _e28 = v_5;
            uint _e29 = i_8;
            uint _e35 = i_8;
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
    float b_10 = (lch.y * sin(h_1));
    float l_5 = ((lch.x + (0.39633778 * a_13)) + (0.21580376 * b_10));
    float m_6 = ((lch.x - (0.105561346 * a_13)) - (0.06385417 * b_10));
    float s_11 = ((lch.x - (0.08948418 * a_13)) - (1.2914855 * b_10));
    float l3_ = ((l_5 * l_5) * l_5);
    float m3_ = ((m_6 * m_6) * m_6);
    float s3_ = ((s_11 * s_11) * s_11);
    const float _e45 = to_srgb1_((((4.0767417 * l3_) - (3.3077116 * m3_)) + (0.23096994 * s3_)));
    const float _e54 = to_srgb1_((((-1.268438 * l3_) + (2.6097574 * m3_)) - (0.34131938 * s3_)));
    const float _e63 = to_srgb1_((((-0.0041960864 * l3_) - (0.7034186 * m3_)) + (1.7076147 * s3_)));
    return float3(_e45, _e54, _e63);
}

float naga_mod(float lhs, float rhs) {
    return lhs - rhs * trunc(lhs / rhs);
}

float4 mix_oklch(float4 a_6, float4 b_5, float u)
{
    float3 p_9 = (float3)0;
    float3 q = (float3)0;
    bool local_35 = (bool)0;
    bool local_36 = (bool)0;
    float delta = (float)0;

    float wa = (a_6.w * (1.0 - u));
    float wb = (b_5.w * u);
    float sum_3 = (wa + wb);
    if ((sum_3 == 0.0)) {
        return (0.0).xxxx;
    }
    float left_1 = (wa / sum_3);
    float right_1 = (wb / sum_3);
    const float3 _e17 = to_oklch(a_6.xyz);
    p_9 = _e17;
    const float3 _e20 = to_oklch(b_5.xyz);
    q = _e20;
    float _e23 = p_9.y;
    if (!((_e23 == 0.0))) {
        local_35 = (left_1 == 0.0);
    } else {
        local_35 = true;
    }
    bool _e32 = local_35;
    if (_e32) {
        float _e35 = q.z;
        p_9.z = _e35;
    }
    float _e37 = q.y;
    if (!((_e37 == 0.0))) {
        local_36 = (right_1 == 0.0);
    } else {
        local_36 = true;
    }
    bool _e46 = local_36;
    if (_e46) {
        float _e49 = p_9.z;
        q.z = _e49;
    }
    float _e51 = q.z;
    float _e53 = p_9.z;
    delta = naga_mod(((_e51 - _e53) + 180.0), 360.0);
    float _e60 = delta;
    if ((_e60 < 0.0)) {
        float _e63 = delta;
        delta = (_e63 + 360.0);
    }
    float _e66 = delta;
    delta = (_e66 - 180.0);
    float _e70 = p_9.x;
    float _e73 = q.x;
    float _e77 = p_9.y;
    float _e80 = q.y;
    float _e84 = p_9.z;
    float _e85 = delta;
    const float3 _e89 = from_oklch(float3(((_e70 * left_1) + (_e73 * right_1)), ((_e77 * left_1) + (_e80 * right_1)), (_e84 + (_e85 * u))));
    return float4((clamp(_e89, (0.0).xxx, (1.0).xxx) * sum_3), sum_3);
}

bool is_finite(float v_8)
{
    return ((asuint(v_8) & 2147483647u) < 2139095040u);
}

float euclid(float v_9, float m_3)
{
    bool local_37 = (bool)0;
    bool local_38 = (bool)0;
    bool local_39 = (bool)0;
    bool local_40 = (bool)0;

    if (!(!((m_3 > 0.0)))) {
        const bool _e8 = is_finite(m_3);
        local_37 = !(_e8);
    } else {
        local_37 = true;
    }
    bool _e11 = local_37;
    if (!(_e11)) {
        const bool _e15 = is_finite(v_9);
        local_38 = !(_e15);
    } else {
        local_38 = true;
    }
    bool _e18 = local_38;
    if (_e18) {
        return 0.0;
    }
    float q_7 = floor((v_9 / m_3));
    const bool _e22 = is_finite(q_7);
    if (!(_e22)) {
        return 0.0;
    }
    float r_5 = (v_9 - (m_3 * q_7));
    const bool _e27 = is_finite(r_5);
    if (!(!(_e27))) {
        local_39 = (r_5 >= m_3);
    } else {
        local_39 = true;
    }
    bool _e34 = local_39;
    if (!(_e34)) {
        local_40 = (r_5 < 0.0);
    } else {
        local_40 = true;
    }
    bool _e41 = local_40;
    return (_e41 ? 0.0 : r_5);
}

GradSample ConstructGradSample(float4 arg0, uint4 arg1, bool arg2) {
    GradSample ret = (GradSample)0;
    ret.value = arg0;
    ret.exact = arg1;
    ret.is_exact = arg2;
    return ret;
}

GradSample eval_gradient_stops(uint at_1, float t_4, uint space, uint count)
{
    uint hi_3 = 0u;
    uint i_9 = 0u;
    bool local_41 = (bool)0;
    bool local_42 = (bool)0;
    float4 value = (float4)0;

    bool loop_init_9 = true;
    [loop] while(true) {
        if (!loop_init_9) {
            uint _e22 = i_9;
            i_9 = (_e22 + 1u);
        }
        loop_init_9 = false;
        uint _e8 = i_9;
        if ((_e8 < count)) {
        } else {
            break;
        }
        {
            uint _e10 = i_9;
            const float4 _e16 = data(((at_1 + (_e10 * 3u)) + 2u));
            if ((_e16.x <= t_4)) {
                uint _e19 = i_9;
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
    if (!(!((delta_1 > 0.0)))) {
        const bool _e72 = is_finite(delta_1);
        local_41 = !(_e72);
    } else {
        local_41 = true;
    }
    bool _e75 = local_41;
    if (_e75) {
        const float4 _e78 = data((a_at + 1u));
        const uint4 _e79 = bytes(_e78);
        const GradSample gradsample_2 = ConstructGradSample(_e78, _e79, true);
        return gradsample_2;
    }
    float u_4 = ((t_4 - oa) / delta_1);
    const float4 _e84 = data(a_at);
    const float4 _e85 = data(b_at);
    if (!((u_4 == 0.0))) {
        local_42 = all((_e84 == _e85));
    } else {
        local_42 = true;
    }
    bool _e94 = local_42;
    if (_e94) {
        const float4 _e97 = data((a_at + 1u));
        const uint4 _e98 = bytes(_e97);
        const GradSample gradsample_3 = ConstructGradSample(_e97, _e98, true);
        return gradsample_3;
    }
    if ((space == 0u)) {
        float4 pa = float4((clamp(_e84.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e84.w, 0.0, 1.0)), clamp(_e84.w, 0.0, 1.0));
        float4 pb = float4((clamp(_e85.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e85.w, 0.0, 1.0)), clamp(_e85.w, 0.0, 1.0));
        value = (pa + ((pb - pa) * u_4));
    } else {
        const float4 _e139 = mix_oklch(_e84, _e85, u_4);
        value = _e139;
    }
    float4 _e140 = value;
    const GradSample gradsample_4 = ConstructGradSample(_e140, (0u).xxxx, false);
    return gradsample_4;
}

float4 premul_stop(float4 c_5)
{
    float a_14 = clamp(c_5.w, 0.0, 1.0);
    return float4((clamp(c_5.xyz, (0.0).xxx, (1.0).xxx) * a_14), a_14);
}

uint4 gradient_color(uint at_2, float t_in, uint extend_3, uint space_1, uint count_1, float2 dt, int x_4, int y_5)
{
    bool local_43 = (bool)0;
    float4 sum = (0.0).xxxx;
    uint i_10 = 0u;
    bool local_44 = (bool)0;
    float phase = 0.0;
    bool local_45 = (bool)0;
    uint hi_4 = 0u;
    uint i_11 = 0u;
    uint l_2 = (uint)0;
    bool local_46 = (bool)0;
    bool local_47 = (bool)0;
    uint r_2 = (uint)0;
    bool local_48 = (bool)0;
    bool local_49 = (bool)0;

    if ((count_1 == 0u)) {
        return (0u).xxxx;
    }
    const float4 _e19 = data(((at_2 + ((count_1 - 1u) * 3u)) + 1u));
    const bool _e20 = is_finite(t_in);
    if (!(_e20)) {
        const uint4 _e22 = bytes(_e19);
        return _e22;
    }
    if ((extend_3 == 0u)) {
        const GradSample _e25 = eval_gradient_stops(at_2, t_in, space_1, count_1);
        if (_e25.is_exact) {
            return _e25.exact;
        }
        const uint4 _e29 = quantize_dithered(_e25.value, x_4, y_5);
        return _e29;
    }
    const float4 _e32 = data((at_2 + 2u));
    float first_1 = _e32.x;
    const float4 _e41 = data(((at_2 + ((count_1 - 1u) * 3u)) + 2u));
    float last_1 = _e41.x;
    float period = (last_1 - first_1);
    if (!(!((period > 0.0)))) {
        const bool _e50 = is_finite(period);
        local_43 = !(_e50);
    } else {
        local_43 = true;
    }
    bool _e53 = local_43;
    if (_e53) {
        const uint4 _e54 = bytes(_e19);
        return _e54;
    }
    float dx_1 = abs(dt.x);
    float dy_2 = abs(dt.y);
    float span = (0.5 * (dx_1 + dy_2));
    const bool _e62 = is_finite(span);
    if (!(_e62)) {
        const uint4 _e64 = bytes(_e19);
        return _e64;
    }
    if ((period <= (dx_1 + dy_2))) {
        bool loop_init_10 = true;
        [loop] while(true) {
            if (!loop_init_10) {
                uint _e124 = i_10;
                i_10 = (_e124 + 1u);
            }
            loop_init_10 = false;
            uint _e72 = i_10;
            if (((_e72 + 1u) < count_1)) {
            } else {
                break;
            }
            {
                uint _e76 = i_10;
                const float4 _e84 = data(((at_2 + ((_e76 + 1u) * 3u)) + 2u));
                uint _e86 = i_10;
                const float4 _e92 = data(((at_2 + (_e86 * 3u)) + 2u));
                float step_1 = max((_e84.x - _e92.x), 0.0);
                if ((step_1 > 0.0)) {
                    const bool _e101 = is_finite(step_1);
                    local_44 = _e101;
                } else {
                    local_44 = false;
                }
                bool _e103 = local_44;
                if (_e103) {
                    uint _e104 = i_10;
                    const float4 _e108 = data((at_2 + (_e104 * 3u)));
                    const float4 _e109 = premul_stop(_e108);
                    uint _e110 = i_10;
                    const float4 _e116 = data((at_2 + ((_e110 + 1u) * 3u)));
                    const float4 _e117 = premul_stop(_e116);
                    float4 _e118 = sum;
                    sum = (_e118 + ((0.5 * (_e109 + _e117)) * step_1));
                }
            }
        }
        float4 _e127 = sum;
        const uint4 _e130 = pack_premul((_e127 / (period).xxxx));
        return _e130;
    }
    if ((extend_3 == 1u)) {
        const float _e136 = euclid((t_in - first_1), period);
        phase = _e136;
    } else {
        if ((period <= 1.7014117e38)) {
            float cycle = (2.0 * period);
            const float _e142 = euclid((t_in - first_1), cycle);
            phase = min(_e142, (cycle - _e142));
        }
    }
    float _e145 = phase;
    float tw = (first_1 + _e145);
    const GradSample _e147 = eval_gradient_stops(at_2, tw, space_1, count_1);
    if ((span == 0.0)) {
        if (_e147.is_exact) {
            return _e147.exact;
        }
        const uint4 _e153 = quantize_dithered(_e147.value, x_4, y_5);
        return _e153;
    }
    const float4 _e154 = data(at_2);
    const float4 _e160 = data((at_2 + ((count_1 - 1u) * 3u)));
    if ((extend_3 == 1u)) {
        local_45 = any((_e154 != _e160));
    } else {
        local_45 = false;
    }
    bool _e168 = local_45;
    if (_e168) {
        float _e169 = phase;
        if ((_e169 < span)) {
            float _e171 = phase;
            const float _e173 = half_plane(-(_e171), dx_1, dy_2);
            const float4 _e174 = premul_stop(_e160);
            const uint4 _e177 = pack_premul(lerp(_e174, _e147.value, _e173));
            return _e177;
        }
        float _e178 = phase;
        if (((period - _e178) < span)) {
            float _e181 = phase;
            const float _e183 = half_plane((_e181 - period), dx_1, dy_2);
            const float4 _e184 = premul_stop(_e154);
            const uint4 _e187 = pack_premul(lerp(_e184, _e147.value, _e183));
            return _e187;
        }
    }
    bool loop_init_11 = true;
    [loop] while(true) {
        if (!loop_init_11) {
            uint _e206 = i_11;
            i_11 = (_e206 + 1u);
        }
        loop_init_11 = false;
        uint _e192 = i_11;
        if ((_e192 < count_1)) {
        } else {
            break;
        }
        {
            uint _e194 = i_11;
            const float4 _e200 = data(((at_2 + (_e194 * 3u)) + 2u));
            if ((_e200.x <= tw)) {
                uint _e203 = i_11;
                hi_4 = (_e203 + 1u);
            } else {
                break;
            }
        }
    }
    uint _e209 = hi_4;
    if ((_e209 >= 2u)) {
        uint _e212 = hi_4;
        l_2 = (_e212 - 1u);
        uint _e216 = l_2;
        const float4 _e222 = data(((at_2 + (_e216 * 3u)) + 2u));
        float edge_6 = _e222.x;
        if (((tw - edge_6) < span)) {
            [loop] while(true) {
                uint _e226 = l_2;
                if ((_e226 > 0u)) {
                    uint _e231 = l_2;
                    const float4 _e239 = data(((at_2 + ((_e231 - 1u) * 3u)) + 2u));
                    local_46 = (_e239.x == edge_6);
                } else {
                    local_46 = false;
                }
                bool _e243 = local_46;
                if (_e243) {
                } else {
                    break;
                }
                {
                    uint _e244 = l_2;
                    l_2 = (_e244 - 1u);
                }
            }
            uint _e247 = l_2;
            const float4 _e251 = data((at_2 + (_e247 * 3u)));
            uint _e252 = hi_4;
            const float4 _e258 = data((at_2 + ((_e252 - 1u) * 3u)));
            uint _e259 = l_2;
            uint _e260 = hi_4;
            if ((_e259 < (_e260 - 1u))) {
                local_47 = any((_e251 != _e258));
            } else {
                local_47 = false;
            }
            bool _e269 = local_47;
            if (_e269) {
                const float _e271 = half_plane((edge_6 - tw), dx_1, dy_2);
                const float4 _e272 = premul_stop(_e251);
                const uint4 _e275 = pack_premul(lerp(_e272, _e147.value, _e271));
                return _e275;
            }
        }
    }
    uint _e276 = hi_4;
    if (((_e276 + 1u) < count_1)) {
        uint _e280 = hi_4;
        const float4 _e286 = data(((at_2 + (_e280 * 3u)) + 2u));
        float edge_7 = _e286.x;
        if (((edge_7 - tw) < span)) {
            uint _e290 = hi_4;
            r_2 = _e290;
            [loop] while(true) {
                uint _e292 = r_2;
                if (((_e292 + 1u) < count_1)) {
                    uint _e298 = r_2;
                    const float4 _e306 = data(((at_2 + ((_e298 + 1u) * 3u)) + 2u));
                    local_48 = (_e306.x == edge_7);
                } else {
                    local_48 = false;
                }
                bool _e310 = local_48;
                if (_e310) {
                } else {
                    break;
                }
                {
                    uint _e311 = r_2;
                    r_2 = (_e311 + 1u);
                }
            }
            uint _e314 = hi_4;
            const float4 _e318 = data((at_2 + (_e314 * 3u)));
            uint _e319 = r_2;
            const float4 _e323 = data((at_2 + (_e319 * 3u)));
            uint _e324 = r_2;
            uint _e325 = hi_4;
            if ((_e324 > _e325)) {
                local_49 = any((_e318 != _e323));
            } else {
                local_49 = false;
            }
            bool _e332 = local_49;
            if (_e332) {
                const float _e334 = half_plane((tw - edge_7), dx_1, dy_2);
                const float4 _e335 = premul_stop(_e323);
                const uint4 _e338 = pack_premul(lerp(_e335, _e147.value, _e334));
                return _e338;
            }
        }
    }
    if (_e147.is_exact) {
        return _e147.exact;
    }
    const uint4 _e342 = quantize_dithered(_e147.value, x_4, y_5);
    return _e342;
}

float4 two_circles(float4 g, float2 q_1)
{
    bool local_50 = (bool)0;
    bool local_51 = (bool)0;
    bool local_52 = (bool)0;
    bool local_53 = (bool)0;
    bool local_54 = (bool)0;
    float near = 0.0;
    float far = (float)0;
    float t_5 = (float)0;
    float2 slope = (0.0).xx;

    float dd = dot(g.xy, g.xy);
    float a_15 = (dd - (g.w * g.w));
    float size_2 = (dd + (g.w * g.w));
    float b_11 = (dot(q_1, g.xy) + (g.z * g.w));
    float c_8 = (dot(q_1, q_1) - (g.z * g.z));
    float disc = ((b_11 * b_11) - (a_15 * c_8));
    if ((size_2 > 0.0)) {
        const bool _e31 = is_finite(size_2);
        local_50 = _e31;
    } else {
        local_50 = false;
    }
    bool _e33 = local_50;
    if (_e33) {
        local_51 = (g.z >= 0.0);
    } else {
        local_51 = false;
    }
    bool _e40 = local_51;
    if (_e40) {
        local_52 = ((g.z + g.w) >= 0.0);
    } else {
        local_52 = false;
    }
    bool sound = local_52;
    if (!(!(sound))) {
        const bool _e54 = is_finite(disc);
        local_53 = !(_e54);
    } else {
        local_53 = true;
    }
    bool _e57 = local_53;
    if (!(_e57)) {
        local_54 = (disc < 0.0);
    } else {
        local_54 = true;
    }
    bool _e64 = local_54;
    if (_e64) {
        return (0.0).xxxx;
    }
    float root = sqrt(disc);
    float s_12 = (b_11 + ((b_11 < 0.0) ? -(root) : root));
    if ((s_12 != 0.0)) {
        near = (c_8 / s_12);
    }
    float _e78 = near;
    far = _e78;
    if ((abs(a_15) > (1e-6 * size_2))) {
        far = (s_12 / a_15);
    }
    float _e85 = near;
    float _e86 = far;
    t_5 = max(_e85, _e86);
    float _e90 = t_5;
    if (((g.z + (_e90 * g.w)) < 0.0)) {
        float _e96 = near;
        float _e97 = far;
        t_5 = min(_e96, _e97);
    }
    float _e100 = t_5;
    float radius = (g.z + (_e100 * g.w));
    float _e105 = t_5;
    float2 e_1 = (q_1 - (g.xy * _e105));
    float run = (dot(e_1, g.xy) + (radius * g.w));
    if ((run != 0.0)) {
        slope = (e_1 / (run).xx);
    }
    float _e120 = t_5;
    float2 _e121 = slope;
    return float4(_e120, _e121, ((radius >= 0.0) ? 1.0 : 0.0));
}

uint4 paint_color(uint at_3, float2 p_10, float4 inline_color, bool use_direct, Sample direct)
{
    Sample request = (Sample)0;
    float t_6 = 1.0;
    float2 dt_1 = (0.0).xx;
    bool local_55 = (bool)0;
    bool local_56 = (bool)0;
    bool local_57 = (bool)0;
    bool local_58 = (bool)0;
    bool local_59 = (bool)0;
    bool local_60 = (bool)0;
    float angle = 0.0;
    bool local_61 = (bool)0;
    bool local_62 = (bool)0;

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
        float2 q_8 = float2((((_e24.x * p_10.x) + (_e24.z * p_10.y)) + _e27.x), (((_e24.y * p_10.x) + (_e24.w * p_10.y)) + _e27.y));
        if ((kind_4 != 4u)) {
            if ((kind_4 == 1u)) {
                float2 d_1 = (_e21.zw - _e21.xy);
                float len2_ = dot(d_1, d_1);
                if ((len2_ > 0.0)) {
                    const bool _e64 = is_finite(len2_);
                    local_55 = _e64;
                } else {
                    local_55 = false;
                }
                bool _e66 = local_55;
                if (_e66) {
                    t_6 = (dot((q_8 - _e21.xy), d_1) / len2_);
                    if ((naga_f2u32(_e10.y) != 0u)) {
                        dt_1 = (float2(dot(d_1, _e24.xy), dot(d_1, _e24.zw)) / (len2_).xx);
                    }
                }
            } else {
                if ((kind_4 == 2u)) {
                    float rx_5 = _e21.z;
                    float ry_5 = _e21.w;
                    if ((rx_5 > 0.0)) {
                        local_56 = (ry_5 > 0.0);
                    } else {
                        local_56 = false;
                    }
                    bool _e93 = local_56;
                    if (_e93) {
                        const bool _e96 = is_finite(rx_5);
                        local_57 = _e96;
                    } else {
                        local_57 = false;
                    }
                    bool _e98 = local_57;
                    if (_e98) {
                        const bool _e101 = is_finite(ry_5);
                        local_58 = _e101;
                    } else {
                        local_58 = false;
                    }
                    bool valid = local_58;
                    if (valid) {
                        float2 d_2 = (q_8 - _e21.xy);
                        if ((rx_5 == ry_5)) {
                            t_6 = (length(d_2) / rx_5);
                        } else {
                            t_6 = length((d_2 / float2(rx_5, ry_5)));
                        }
                        if ((naga_f2u32(_e10.y) != 0u)) {
                            float _e118 = t_6;
                            local_59 = (_e118 > 0.0);
                        } else {
                            local_59 = false;
                        }
                        bool _e122 = local_59;
                        if (_e122) {
                            float _e125 = t_6;
                            const bool _e126 = is_finite(_e125);
                            local_60 = _e126;
                        } else {
                            local_60 = false;
                        }
                        bool _e128 = local_60;
                        if (_e128) {
                            float2 u_5 = (d_2 / float2(rx_5, ry_5));
                            float _e131 = t_6;
                            float2 g_1 = ((u_5 / (_e131).xx) / float2(rx_5, ry_5));
                            dt_1 = float2(dot(g_1, _e24.xy), dot(g_1, _e24.zw));
                        }
                    }
                } else {
                    if ((kind_4 == 5u)) {
                        const float4 _e143 = two_circles(_e21, q_8);
                        if ((_e143.w == 0.0)) {
                            return (0u).xxxx;
                        }
                        t_6 = _e143.x;
                        dt_1 = float2(dot(_e143.yz, _e24.xy), dot(_e143.yz, _e24.zw));
                    } else {
                        float2 d_3 = (q_8 - _e21.xy);
                        if (!((d_3.x != 0.0))) {
                            local_61 = (d_3.y != 0.0);
                        } else {
                            local_61 = true;
                        }
                        bool _e171 = local_61;
                        if (_e171) {
                            angle = atan2(d_3.y, d_3.x);
                        }
                        float _e175 = angle;
                        const float _e179 = euclid((_e175 - _e21.z), TAU);
                        t_6 = (_e179 / TAU);
                        if ((naga_f2u32(_e10.y) != 0u)) {
                            float len2_1 = dot(d_3, d_3);
                            if ((len2_1 > 0.0)) {
                                const bool _e191 = is_finite(len2_1);
                                local_62 = _e191;
                            } else {
                                local_62 = false;
                            }
                            bool _e193 = local_62;
                            if (_e193) {
                                float scale_2 = (1.0 / (TAU * len2_1));
                                float2 g_2 = float2((-(d_3.y) * scale_2), (d_3.x * scale_2));
                                dt_1 = float2(dot(g_2, _e24.xy), dot(g_2, _e24.zw));
                            }
                        }
                    }
                }
            }
            int2 pixel = naga_f2i32(floor(p_10));
            float _e213 = t_6;
            float2 _e220 = dt_1;
            const uint4 _e223 = gradient_color((at_3 + 4u), _e213, naga_f2u32(_e10.y), naga_f2u32(_e10.z), naga_f2u32(_e10.w), _e220, pixel.x, pixel.y);
            return _e223;
        }
        request.p = q_8;
        request.size = naga_f2i32(_e21.xy);
        request.source = float4(0.0, 0.0, _e21.x, _e21.y);
        request.extend = uint2(naga_f2u32(_e21.z), naga_f2u32(_e21.w));
        request.nearest = (_e10.y == 0.0);
        request.lod = _e10.z;
        request.levels = naga_f2u32(_e10.w);
        request.offset = naga_f2i32(_e27.zw);
    }
    Sample _e252 = request;
    const uint4 _e253 = image_sample(_e252);
    return _e253;
}

Shape inner_shape(Shape s_7, float4 w)
{
    float4 rx = (float4)0;
    float4 ry = (float4)0;
    float scale = 1.0;

    float4 rect_2 = float4((s_7.rect.x + w.w), (s_7.rect.y + w.x), ((s_7.rect.z - w.w) - w.y), ((s_7.rect.w - w.x) - w.z));
    rx = max((s_7.rx - float4(w.w, w.y, w.y, w.w)), (0.0).xxxx);
    ry = max((s_7.ry - float4(w.x, w.x, w.z, w.z)), (0.0).xxxx);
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
    const Shape shape_1 = ConstructShape(rect_2, _e120, _e121, s_7.smoothness);
    return shape_1;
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

float2 local_point(Varyings v_10, float2 device)
{
    float4 m_7 = v_10.m;
    return float2((((m_7.x * device.x) + (m_7.z * device.y)) + v_10.t.x), (((m_7.y * device.x) + (m_7.w * device.y)) + v_10.t.y));
}

float erf(float x_5)
{
    float a_16 = abs(x_5);
    float t_15 = (1.0 / (1.0 + (0.3275911 * a_16)));
    float y_10 = (1.0 - ((((((((((1.0614054 * t_15) - 1.4531521) * t_15) + 1.4214138) * t_15) - 0.28449672) * t_15) + 0.2548296) * t_15) * exp((-(a_16) * a_16))));
    return (float(sign(x_5)) * y_10);
}

float corner_inset(float rx_1, float ry_1, float dy, float smoothness_1)
{
    bool local_63 = (bool)0;
    bool local_64 = (bool)0;
    bool local_65 = (bool)0;
    float t_7 = (float)0;
    int i_12 = int(0);

    if (!((rx_1 <= 0.0))) {
        local_63 = (ry_1 <= 0.0);
    } else {
        local_63 = true;
    }
    bool _e12 = local_63;
    if (!(_e12)) {
        local_64 = (dy >= ry_1);
    } else {
        local_64 = true;
    }
    bool _e18 = local_64;
    if (_e18) {
        return 0.0;
    }
    float v_23 = clamp(((ry_1 - dy) / ry_1), 0.0, 1.0);
    if ((smoothness_1 == 0.0)) {
        local_65 = (rx_1 == ry_1);
    } else {
        local_65 = false;
    }
    bool _e31 = local_65;
    if (_e31) {
        return (rx_1 * (1.0 - sqrt(max((1.0 - (v_23 * v_23)), 0.0))));
    }
    const float _e41 = corner_control(smoothness_1);
    t_7 = v_23;
    bool loop_init_12 = true;
    [loop] while(true) {
        if (!loop_init_12) {
            int _e66 = i_12;
            i_12 = asint(asuint(_e66) + asuint(int(1)));
        }
        loop_init_12 = false;
        int _e45 = i_12;
        if ((_e45 < int(6))) {
        } else {
            break;
        }
        {
            float _e48 = t_7;
            const float _e51 = cubic_axis((1.0 - _e48), _e41);
            float f_2 = (_e51 - v_23);
            float _e53 = t_7;
            const float _e56 = cubic_tangent((1.0 - _e53), _e41);
            float derivative_1 = -(_e56);
            if ((derivative_1 == 0.0)) {
                break;
            }
            float _e60 = t_7;
            t_7 = clamp((_e60 - (f_2 / derivative_1)), 0.0, 1.0);
        }
    }
    float _e69 = t_7;
    const float _e70 = cubic_axis(_e69, _e41);
    return (rx_1 * (1.0 - _e70));
}

float blurred_shape(Shape s_8, float2 p_11, float sigma)
{
    float total = 0.0;
    int band = int(0);
    float lo_3 = (float)0;
    float hi_5 = (float)0;
    int i_13 = (int)0;
    float3 left_corner = (float3)0;
    float3 right_corner = (float3)0;

    float left_2 = s_8.rect.x;
    float top_1 = s_8.rect.y;
    float right_2 = (s_8.rect.x + s_8.rect.z);
    float bottom_2 = (s_8.rect.y + s_8.rect.w);
    float k_6 = (1.0 / (sigma * 1.4142135));
    float reach = (3.5 * sigma);
    float top_h = max(s_8.ry.x, s_8.ry.y);
    float bottom_h = max(s_8.ry.z, s_8.ry.w);
    float mid_top = (top_1 + top_h);
    float mid_bottom = (bottom_2 - bottom_h);
    if ((mid_bottom > mid_top)) {
        const float _e41 = erf(((right_2 - p_11.x) * k_6));
        const float _e45 = erf(((left_2 - p_11.x) * k_6));
        float fx = (_e41 - _e45);
        const float _e50 = erf(((mid_bottom - p_11.y) * k_6));
        const float _e54 = erf(((mid_top - p_11.y) * k_6));
        float fy = (_e50 - _e54);
        total = ((fx * fy) * 0.25);
    }
    bool loop_init_13 = true;
    [loop] while(true) {
        if (!loop_init_13) {
            int _e186 = band;
            band = asint(asuint(_e186) + asuint(int(1)));
        }
        loop_init_13 = false;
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
            lo_3 = max(_e70, (p_11.y - reach));
            float _e74 = hi_5;
            hi_5 = min(_e74, (p_11.y + reach));
            float _e78 = hi_5;
            float _e79 = lo_3;
            if (!((_e78 > _e79))) {
                continue;
            }
            float _e82 = hi_5;
            float _e83 = lo_3;
            float step_2 = ((_e82 - _e83) / 8.0);
            i_13 = int(0);
            bool loop_init_14 = true;
            [loop] while(true) {
                if (!loop_init_14) {
                    int _e183 = i_13;
                    i_13 = asint(asuint(_e183) + asuint(int(1)));
                }
                loop_init_14 = false;
                int _e89 = i_13;
                if ((_e89 < int(8))) {
                } else {
                    break;
                }
                {
                    float _e92 = lo_3;
                    int _e93 = i_13;
                    float y_11 = (_e92 + ((float(_e93) + 0.5) * step_2));
                    float from_top = (y_11 - top_1);
                    float from_bottom = (bottom_2 - y_11);
                    left_corner = (0.0).xxx;
                    right_corner = (0.0).xxx;
                    if ((from_top < s_8.ry.x)) {
                        left_corner = float3(s_8.rx.x, s_8.ry.x, from_top);
                    } else {
                        if ((from_bottom < s_8.ry.w)) {
                            left_corner = float3(s_8.rx.w, s_8.ry.w, from_bottom);
                        }
                    }
                    if ((from_top < s_8.ry.y)) {
                        right_corner = float3(s_8.rx.y, s_8.ry.y, from_top);
                    } else {
                        if ((from_bottom < s_8.ry.z)) {
                            right_corner = float3(s_8.rx.z, s_8.ry.z, from_bottom);
                        }
                    }
                    float _e140 = left_corner.x;
                    float _e142 = left_corner.y;
                    float _e144 = left_corner.z;
                    const float _e146 = corner_inset(_e140, _e142, _e144, s_8.smoothness);
                    float _e148 = right_corner.x;
                    float _e150 = right_corner.y;
                    float _e152 = right_corner.z;
                    const float _e154 = corner_inset(_e148, _e150, _e152, s_8.smoothness);
                    float l_6 = (left_2 + _e146);
                    float r_6 = (right_2 - _e154);
                    if ((r_6 > l_6)) {
                        const float _e161 = erf(((r_6 - p_11.x) * k_6));
                        const float _e165 = erf(((l_6 - p_11.x) * k_6));
                        float fx_1 = (_e161 - _e165);
                        float d_4 = ((y_11 - p_11.y) / sigma);
                        float weight_2 = (exp(((-0.5 * d_4) * d_4)) / (2.5066283 * sigma));
                        float _e177 = total;
                        total = (_e177 + (((fx_1 * 0.5) * weight_2) * step_2));
                    }
                }
            }
        }
    }
    float _e189 = total;
    return clamp(_e189, 0.0, 1.0);
}

Shape drawn_shape(Varyings v_11, bool inner)
{
    Shape outer = ConstructShape(v_11.rect, v_11.rx, v_11.ry, v_11.t.z);
    if (inner) {
        const Shape _e12 = inner_shape(outer, max(v_11.p, (0.0).xxxx));
        const Shape shape_2 = _e12;
        return shape_2;
    }
    const Shape shape_3 = outer;
    return shape_3;
}

float2 shape_pair(Varyings v_12, uint kind, float2 local_66)
{
    int count_2 = int(1);
    bool local_67 = (bool)0;
    bool local_68 = (bool)0;
    bool local_69 = (bool)0;
    float2 result = (0.0).xx;
    int n_3 = int(0);
    Shape s_9 = (Shape)0;

    uint flags_1 = v_12.ids.x;
    if ((kind == KIND_BORDER)) {
        local_67 = ((flags_1 & 24576u) == 0u);
    } else {
        local_67 = false;
    }
    bool solid_border = local_67;
    if (!(solid_border)) {
        if ((kind == KIND_SHADOW)) {
            local_69 = ((flags_1 & HARD) != 0u);
        } else {
            local_69 = false;
        }
        bool _e29 = local_69;
        local_68 = _e29;
    } else {
        local_68 = true;
    }
    bool _e31 = local_68;
    if (_e31) {
        count_2 = int(2);
    }
    bool loop_init_15 = true;
    [loop] while(true) {
        if (!loop_init_15) {
            int _e69 = n_3;
            n_3 = asint(asuint(_e69) + asuint(int(1)));
        }
        loop_init_15 = false;
        int _e38 = n_3;
        int _e39 = count_2;
        if ((_e38 < _e39)) {
        } else {
            break;
        }
        {
            s_9 = ConstructShape(v_12.rect, v_12.rx, v_12.ry, v_12.t.z);
            int _e48 = n_3;
            if ((_e48 == int(1))) {
                if ((kind == KIND_BORDER)) {
                    const Shape _e54 = drawn_shape(v_12, true);
                    s_9 = _e54;
                } else {
                    s_9 = ConstructShape(v_12.p, v_12.q, v_12.q, v_12.t.z);
                }
            }
            Shape _e61 = s_9;
            const float _e63 = shape_coverage(_e61, local_66, v_12.m);
            int _e64 = n_3;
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

float2 clip_pair(Varyings v_13, uint kind_1, float2 device_1)
{
    float2 result_1 = (1.0).xx;
    bool local_70 = (bool)0;
    bool local_71 = (bool)0;
    bool local_72 = (bool)0;
    int count_3 = int(1);
    bool local_73 = (bool)0;
    int n_4 = int(0);
    Shape s_10 = (Shape)0;

    if ((v_13.ids.z == NONE)) {
        float2 _e10 = result_1;
        return _e10;
    }
    if (!((kind_1 == KIND_FILL))) {
        local_70 = (kind_1 == KIND_IMAGE);
    } else {
        local_70 = true;
    }
    bool _e19 = local_70;
    if (!(_e19)) {
        local_71 = (kind_1 == KIND_BORDER);
    } else {
        local_71 = true;
    }
    bool shaped = local_71;
    if (shaped) {
        local_72 = all((v_13.m == float4(1.0, 0.0, 0.0, 1.0)));
    } else {
        local_72 = false;
    }
    bool moved = local_72;
    if ((kind_1 == KIND_BORDER)) {
        local_73 = ((v_13.ids.x & 24576u) == 0u);
    } else {
        local_73 = false;
    }
    bool _e52 = local_73;
    if (_e52) {
        count_3 = int(2);
    }
    bool loop_init_16 = true;
    [loop] while(true) {
        if (!loop_init_16) {
            int _e84 = n_4;
            n_4 = asint(asuint(_e84) + asuint(int(1)));
        }
        loop_init_16 = false;
        int _e56 = n_4;
        int _e57 = count_3;
        if ((_e56 < _e57)) {
        } else {
            break;
        }
        {
            int _e59 = n_4;
            const Shape _e62 = drawn_shape(v_13, (_e59 == int(1)));
            s_10 = _e62;
            float4 _e66 = s_10.rect;
            float4 _e72 = s_10.rect;
            s_10.rect = float4((_e66.xy - v_13.t.xy), _e72.zw);
            Shape _e77 = s_10;
            const float _e78 = clip_coverage(v_13.ids.z, device_1, _e77, moved);
            int _e79 = n_4;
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

Sides border_sides(Varyings v_14, float2 local_74)
{
    int first = int(-1);
    int second = int(-1);
    int i_14 = int(0);
    bool local_75 = (bool)0;
    bool local_76 = (bool)0;
    float weight = 1.0;
    float2 normals[4] = Constructarray4_float2_(float2(0.0, 1.0), float2(-1.0, 0.0), float2(0.0, -1.0), float2(1.0, 0.0));

    float4 width_2 = max(v_14.p, (0.0).xxxx);
    float4 r_7 = v_14.rect;
    float4 side_distance = float4((local_74.y - r_7.y), ((r_7.x + r_7.z) - local_74.x), ((r_7.y + r_7.w) - local_74.y), (local_74.x - r_7.x));
    bool4 has_side = (width_2 > (0.0).xxxx);
    float4 divisor = (has_side ? width_2 : (1.0).xxxx);
    float4 score = (side_distance / divisor);
    bool loop_init_17 = true;
    [loop] while(true) {
        if (!loop_init_17) {
            int _e72 = i_14;
            i_14 = asint(asuint(_e72) + asuint(int(1)));
        }
        loop_init_17 = false;
        int _e37 = i_14;
        if ((_e37 < int(4))) {
        } else {
            break;
        }
        {
            int _e40 = i_14;
            if (!(has_side[min(uint(_e40), 3u)])) {
                continue;
            }
            int _e43 = first;
            if (!((_e43 < int(0)))) {
                int _e49 = i_14;
                int _e51 = first;
                local_75 = (score[min(uint(_e49), 3u)] < score[min(uint(_e51), 3u)]);
            } else {
                local_75 = true;
            }
            bool _e55 = local_75;
            if (_e55) {
                int _e56 = first;
                second = _e56;
                int _e57 = i_14;
                first = _e57;
            } else {
                int _e58 = second;
                if (!((_e58 < int(0)))) {
                    int _e64 = i_14;
                    int _e66 = second;
                    local_76 = (score[min(uint(_e64), 3u)] < score[min(uint(_e66), 3u)]);
                } else {
                    local_76 = true;
                }
                bool _e70 = local_76;
                if (_e70) {
                    int _e71 = i_14;
                    second = _e71;
                }
            }
        }
    }
    int _e77 = second;
    if ((_e77 >= int(0))) {
        int _e94 = first;
        float2 _e96 = normals[min(uint(_e94), 3u)];
        int _e97 = first;
        int _e101 = second;
        float2 _e103 = normals[min(uint(_e101), 3u)];
        int _e104 = second;
        float2 n_7 = ((_e96 / (divisor[min(uint(_e97), 3u)]).xx) - (_e103 / (divisor[min(uint(_e104), 3u)]).xx));
        int _e109 = first;
        int _e111 = second;
        const float _e134 = half_plane((score[min(uint(_e109), 3u)] - score[min(uint(_e111), 3u)]), abs(((n_7.x * v_14.m.x) + (n_7.y * v_14.m.y))), abs(((n_7.x * v_14.m.z) + (n_7.y * v_14.m.w))));
        weight = _e134;
    }
    int _e135 = first;
    int _e136 = second;
    float _e137 = weight;
    const Sides sides_2 = ConstructSides(_e135, _e136, _e137);
    return sides_2;
}

uint correct_coverage(uint v_15, float gamma)
{
    if ((v_15 == 0u)) {
        return 0u;
    }
    const uint _e9 = byte(pow((float(v_15) / 255.0), gamma));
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
    uint a_17 = _e13.x;
    return (a_17).xxxx;
}

uint4 glyph_sample(Varyings v_16, uint kind_2, float2 device_2)
{
    int count_4 = int(1);
    int2 base = (int2)0;
    float2 uv_1 = (0.0).xx;
    float4 sum_1 = (0.0).xxxx;
    int n_5 = int(0);
    int2 at_4 = (int2)0;
    float weight_1 = (float)0;
    bool local_77 = (bool)0;
    bool local_78 = (bool)0;
    bool local_79 = (bool)0;

    base = naga_f2i32((floor(device_2) + v_16.p.xy));
    if ((kind_2 == KIND_GLYPH_AFFINE)) {
        count_4 = int(4);
        const float2 _e17 = local_point(v_16, device_2);
        float2 q_9 = (_e17 - (0.5).xx);
        float2 f_3 = floor(q_9);
        uv_1 = (q_9 - f_3);
        base = naga_f2i32(clamp(f_3, (-100000000.0).xx, (100000000.0).xx));
    }
    bool loop_init_18 = true;
    [loop] while(true) {
        if (!loop_init_18) {
            int _e121 = n_5;
            n_5 = asint(asuint(_e121) + asuint(int(1)));
        }
        loop_init_18 = false;
        int _e34 = n_5;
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
                int _e43 = n_5;
                int _e46 = n_5;
                int2 step_3 = int2((_e43 & int(1)), (_e46 >> 1u));
                int2 _e50 = base;
                at_4 = asint(asuint(_e50) + asuint(step_3));
                int2 size_3 = naga_f2i32(v_16.p.zw);
                int _e56 = at_4.x;
                if (!((_e56 < int(0)))) {
                    int _e63 = at_4.y;
                    local_77 = (_e63 < int(0));
                } else {
                    local_77 = true;
                }
                bool _e67 = local_77;
                if (!(_e67)) {
                    int _e72 = at_4.x;
                    local_78 = (_e72 >= size_3.x);
                } else {
                    local_78 = true;
                }
                bool _e76 = local_78;
                if (!(_e76)) {
                    int _e81 = at_4.y;
                    local_79 = (_e81 >= size_3.y);
                } else {
                    local_79 = true;
                }
                bool _e85 = local_79;
                if (_e85) {
                    continue;
                }
                float _e87 = uv_1.x;
                float _e91 = uv_1.x;
                float _e97 = uv_1.y;
                float _e101 = uv_1.y;
                weight_1 = (((step_3.x == int(1)) ? _e91 : (1.0 - _e87)) * ((step_3.y == int(1)) ? _e101 : (1.0 - _e97)));
                int2 _e107 = at_4;
                at_4 = asint(asuint(_e107) + asuint(naga_f2i32(v_16.p.xy)));
            }
            float4 _e112 = sum_1;
            int2 _e115 = at_4;
            const uint4 _e116 = glyph_texel(v_16.ids.x, _e115);
            float _e118 = weight_1;
            sum_1 = (_e112 + (float4(_e116) * _e118));
        }
    }
    float4 _e124 = sum_1;
    return naga_f2u32((_e124 + (0.5).xxxx));
}

Pixel glyph_pixel(Varyings v_17, uint4 texel, uint4 color_1, uint coverage)
{
    float gamma_1 = (float)0;
    uint3 t_8 = (uint3)0;
    bool local_80 = (bool)0;

    uint flags_2 = v_17.ids.x;
    if (((flags_2 & FORMAT_BGRA) != 0u)) {
        const uint4 _e10 = scale_px(texel, coverage);
        const Pixel _e11 = solid_pixel(_e10);
        const Pixel pixel_2 = _e11;
        return pixel_2;
    }
    gamma_1 = v_17.t.w;
    if ((v_17.ids.y != NONE)) {
        const float _e19 = luminance_gamma(color_1);
        gamma_1 = _e19;
    }
    t_8 = texel.xyz;
    if (((flags_2 & LCD) == 0u)) {
        local_80 = ((flags_2 & FORMAT_LCD) != 0u);
    } else {
        local_80 = false;
    }
    bool _e33 = local_80;
    if (_e33) {
        t_8 = (naga_div((((texel.x + (2u * texel.y)) + texel.z) + 2u), 4u)).xxx;
    }
    uint _e47 = t_8.x;
    float _e48 = gamma_1;
    const uint _e49 = correct_coverage(_e47, _e48);
    const uint _e50 = mul255_(_e49, coverage);
    uint _e52 = t_8.y;
    float _e53 = gamma_1;
    const uint _e54 = correct_coverage(_e52, _e53);
    const uint _e55 = mul255_(_e54, coverage);
    uint _e57 = t_8.z;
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

Sample ZeroValueSample() {
    return (Sample)0;
}

Pixel shade(Varyings v_18)
{
    Varyings u_1 = (Varyings)0;
    float2 cover = (0.0).xx;
    Sides sides = ConstructSides(int(-1), int(-1), 1.0);
    uint4 texel_1 = (0u).xxxx;
    int paints = int(1);
    float4 extra = (0.0).xxxx;
    bool local_81 = (bool)0;
    bool local_82 = (bool)0;
    bool local_83 = (bool)0;
    float ring = 0.0;
    float outside = 0.0;
    float dash = (float)0;
    bool local_84 = (bool)0;
    Sample direct_1 = ZeroValueSample();
    uint opacity = 255u;
    bool local_85 = (bool)0;
    float4 q_2 = (float4)0;
    float2 t_9 = (float2)0;
    uint at_5 = (uint)0;
    bool local_86 = (bool)0;
    float2 corner = (float2)0;
    uint4 color_2 = (0u).xxxx;
    uint4 other = (0u).xxxx;
    uint4 fill = (0u).xxxx;
    int n_6 = int(0);
    uint record = (uint)0;
    float4 inline_color_1 = (float4)0;
    bool sampled = (bool)0;
    int side = (int)0;
    bool local_87 = (bool)0;
    float area_1 = 0.0;
    float m8_ = (float)0;
    float side_1 = (float)0;
    bool local_88 = (bool)0;
    bool local_89 = (bool)0;
    float t_10 = 0.0;

    float2 _e5 = globals.origin;
    float2 device_3 = (v_18.position.xy + _e5);
    uint flags_3 = v_18.ids.x;
    uint kind_5 = (flags_3 & 255u);
    const Pixel _e13 = solid_pixel((0u).xxxx);
    u_1 = v_18;
    u_1.rect = float4(0.0, 0.0, v_18.rect.zw);
    if ((kind_5 == KIND_SHADOW)) {
        u_1.p = float4((v_18.p.xy - v_18.rect.xy), v_18.p.zw);
    }
    const float2 _e32 = local_point(v_18, device_3);
    float2 local_91 = (_e32 - v_18.rect.xy);
    bool patterned = ((flags_3 & 24576u) != 0u);
    if (!((kind_5 == KIND_FILL))) {
        local_81 = (kind_5 == KIND_IMAGE);
    } else {
        local_81 = true;
    }
    bool _e64 = local_81;
    if (_e64) {
        Varyings _e65 = u_1;
        const float2 _e66 = shape_pair(_e65, kind_5, local_91);
        cover = _e66;
        float _e68 = cover.x;
        if ((_e68 == 0.0)) {
            const Pixel pixel_5 = _e13;
            return pixel_5;
        }
    } else {
        if ((kind_5 == KIND_BORDER)) {
            Varyings _e73 = u_1;
            const float2 _e74 = shape_pair(_e73, kind_5, local_91);
            cover = _e74;
            float _e76 = cover.x;
            if ((_e76 <= 0.0)) {
                const Pixel pixel_6 = _e13;
                return pixel_6;
            }
            if (((flags_3 & ONE_BRUSH) == 0u)) {
                Varyings _e83 = u_1;
                const Sides _e84 = border_sides(_e83, local_91);
                sides = _e84;
                int _e86 = sides.second;
                if ((_e86 >= int(0))) {
                    paints = int(2);
                }
            }
            if (!(patterned)) {
                local_82 = ((flags_3 & FILL) != 0u);
            } else {
                local_82 = true;
            }
            bool _e98 = local_82;
            if (_e98) {
                const float4 _e101 = data(v_18.ids.w);
                extra = _e101;
            }
        } else {
            if ((kind_5 == KIND_SHADOW)) {
                Varyings _e104 = u_1;
                const float2 _e105 = shape_pair(_e104, kind_5, local_91);
                cover = _e105;
                float _e107 = cover.x;
                if ((_e107 == (((flags_3 & INSET) != 0u) ? 0.0 : 1.0))) {
                    const Pixel pixel_7 = _e13;
                    return pixel_7;
                }
                paints = int(0);
                if (((flags_3 & HARD) == 0u)) {
                    float sigma_1 = sqrt(((v_18.t.w * v_18.t.w) + 0.083333336));
                    float4 _e131 = u_1.p;
                    const float _e137 = blurred_shape(ConstructShape(_e131, v_18.q, v_18.q, v_18.t.z), local_91, sigma_1);
                    cover.y = _e137;
                }
            } else {
                if (!((kind_5 == KIND_GLYPH))) {
                    local_83 = (kind_5 == KIND_GLYPH_AFFINE);
                } else {
                    local_83 = true;
                }
                bool _e146 = local_83;
                if (_e146) {
                    const uint4 _e147 = glyph_sample(v_18, kind_5, device_3);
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
                    int2 uv_4 = naga_f2i32((floor(device_3) + v_18.p.xy));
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
    const float2 _e181 = clip_pair(v_18, kind_5, device_3);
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
            int2 uv_5 = naga_f2i32((floor(device_3) + _e195.xy));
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
            local_84 = ((flags_3 & FILL) == 0u);
        } else {
            local_84 = false;
        }
        bool _e239 = local_84;
        if (_e239) {
            const Pixel pixel_11 = _e13;
            return pixel_11;
        }
    }
    if (!((kind_5 == KIND_IMAGE))) {
        local_85 = ((flags_3 & IMAGE_FILL) != 0u);
    } else {
        local_85 = true;
    }
    bool _e254 = local_85;
    if (_e254) {
        q_2 = v_18.q;
        t_9 = v_18.color.xy;
        at_5 = v_18.ids.y;
        direct_1.source = v_18.p;
        if ((kind_5 == KIND_IMAGE)) {
            direct_1.size = int2(int((v_18.ids.w & 65535u)), int((v_18.ids.w >> 16u)));
            direct_1.nearest = ((flags_3 & NEAREST) != 0u);
            direct_1.lod = v_18.t.w;
            direct_1.levels = naga_f2u32(v_18.color.z);
        } else {
            float _e292 = extra.w;
            at_5 = naga_f2u32(_e292);
            uint _e294 = at_5;
            const float4 _e295 = data(_e294);
            q_2 = _e295;
            uint _e296 = at_5;
            const float4 _e299 = data((_e296 + 1u));
            t_9 = _e299.xy;
            direct_1.levels = naga_f2u32(_e299.z);
            opacity = naga_f2u32(_e299.w);
            uint _e307 = at_5;
            const float4 _e310 = data((_e307 + 2u));
            direct_1.source = _e310;
            uint _e311 = at_5;
            const float4 _e314 = data((_e311 + 3u));
            direct_1.size = naga_f2i32(_e314.xy);
            direct_1.lod = _e314.z;
            direct_1.nearest = (_e314.w != 0.0);
            uint _e324 = at_5;
            at_5 = (_e324 + 4u);
        }
        float _e329 = q_2.x;
        float _e333 = q_2.z;
        float _e338 = t_9.x;
        float _e341 = q_2.y;
        float _e345 = q_2.w;
        float _e350 = t_9.y;
        direct_1.p = float2((((_e329 * device_3.x) + (_e333 * device_3.y)) + _e338), (((_e341 * device_3.x) + (_e345 * device_3.y)) + _e350));
        if (((flags_3 & 1572864u) != 0u)) {
            local_86 = all((v_18.m == float4(1.0, 0.0, 0.0, 1.0)));
        } else {
            local_86 = false;
        }
        bool _e368 = local_86;
        if (_e368) {
            float4 _e370 = direct_1.source;
            corner = _e370.xy;
            uint _e373 = at_5;
            if ((_e373 != NONE)) {
                uint _e376 = at_5;
                const float4 _e377 = data(_e376);
                corner = _e377.xy;
            }
            float2 _e380 = corner;
            float4 _e381 = q_2;
            direct_1.p = (_e380 + (_e381.xw * local_91));
        }
    }
    bool loop_init_19 = true;
    [loop] while(true) {
        if (!loop_init_19) {
            int _e451 = n_6;
            n_6 = asint(asuint(_e451) + asuint(int(1)));
        }
        loop_init_19 = false;
        int _e396 = n_6;
        if ((_e396 < int(3))) {
        } else {
            break;
        }
        {
            record = v_18.ids.y;
            inline_color_1 = v_18.color;
            sampled = (kind_5 == KIND_IMAGE);
            int _e407 = n_6;
            if ((_e407 < int(2))) {
                int _e410 = n_6;
                int _e411 = paints;
                if ((_e410 >= _e411)) {
                    continue;
                }
                int _e414 = sides.first;
                if ((_e414 >= int(0))) {
                    int _e418 = sides.first;
                    side = _e418;
                    int _e420 = n_6;
                    if ((_e420 == int(1))) {
                        int _e424 = sides.second;
                        side = _e424;
                    }
                    int _e426 = side;
                    const uint _e428 = index_of(v_18.q[min(uint(_e426), 3u)]);
                    record = _e428;
                }
            } else {
                if (((flags_3 & FILL) == 0u)) {
                    continue;
                }
                float _e434 = extra.z;
                const uint _e435 = index_of(_e434);
                record = _e435;
                sampled = ((flags_3 & IMAGE_FILL) != 0u);
            }
            uint _e440 = record;
            float4 _e441 = inline_color_1;
            bool _e442 = sampled;
            Sample _e443 = direct_1;
            const uint4 _e444 = paint_color(_e440, device_3, _e441, _e442, _e443);
            int _e445 = n_6;
            if ((_e445 == int(0))) {
                color_2 = _e444;
            } else {
                int _e448 = n_6;
                if ((_e448 == int(1))) {
                    other = _e444;
                } else {
                    fill = _e444;
                }
            }
        }
    }
    if (!((kind_5 == KIND_GLYPH))) {
        local_87 = (kind_5 == KIND_GLYPH_AFFINE);
    } else {
        local_87 = true;
    }
    bool _e462 = local_87;
    if (_e462) {
        uint4 _e463 = texel_1;
        uint4 _e464 = color_2;
        const uint _e465 = byte(clip_);
        const Pixel _e466 = glyph_pixel(v_18, _e463, _e464, _e465);
        const Pixel pixel_12 = _e466;
        return pixel_12;
    }
    if ((kind_5 == KIND_SHADOW)) {
        bool inset = ((flags_3 & INSET) != 0u);
        if (((flags_3 & HARD) != 0u)) {
            float _e480 = cover.x;
            float _e482 = cover.y;
            float overlap_1 = min(_e480, _e482);
            float _e485 = cover.y;
            float _e487 = cover.x;
            area_1 = ((inset ? _e487 : _e485) - overlap_1);
        } else {
            float _e491 = cover.y;
            const uint _e492 = byte(_e491);
            m8_ = float(_e492);
            float _e496 = cover.x;
            side_1 = (1.0 - _e496);
            if (inset) {
                float _e500 = m8_;
                m8_ = (255.0 - _e500);
                float _e504 = cover.x;
                side_1 = _e504;
            }
            float _e505 = m8_;
            float _e508 = side_1;
            area_1 = ((_e505 / 255.0) * _e508);
        }
        const uint4 _e511 = bytes(v_18.color);
        float _e512 = area_1;
        const uint _e516 = byte((max(_e512, 0.0) * clip_));
        const uint4 _e517 = scale_px(_e511, _e516);
        const Pixel _e518 = solid_pixel(_e517);
        const Pixel pixel_13 = _e518;
        return pixel_13;
    }
    if ((kind_5 == KIND_IMAGE)) {
        uint4 _e521 = color_2;
        const uint4 _e525 = scale_px(_e521, naga_f2u32(v_18.color.w));
        float _e527 = cover.x;
        const uint _e529 = byte((_e527 * clip_));
        const uint4 _e530 = scale_px(_e525, _e529);
        const Pixel _e531 = solid_pixel(_e530);
        const Pixel pixel_14 = _e531;
        return pixel_14;
    }
    if ((kind_5 != KIND_BORDER)) {
        uint4 _e534 = color_2;
        float _e536 = cover.x;
        const uint _e538 = byte((_e536 * clip_));
        const uint4 _e539 = scale_px(_e534, _e538);
        const Pixel _e540 = solid_pixel(_e539);
        const Pixel pixel_15 = _e540;
        return pixel_15;
    }
    int _e542 = sides.second;
    if ((_e542 >= int(0))) {
        float _e548 = sides.weight;
        local_88 = (_e548 != 1.0);
    } else {
        local_88 = false;
    }
    bool _e552 = local_88;
    if (_e552) {
        uint4 _e553 = color_2;
        const float4 _e554 = to_unorm(_e553);
        uint4 _e555 = other;
        const float4 _e556 = to_unorm(_e555);
        float _e559 = sides.weight;
        const uint4 _e562 = pack_premul((_e556 + ((_e554 - _e556) * _e559)));
        color_2 = _e562;
    }
    if (((flags_3 & ONE_BRUSH) == 0u)) {
        int _e570 = sides.first;
        local_89 = (_e570 < int(0));
    } else {
        local_89 = false;
    }
    bool _e574 = local_89;
    if (_e574) {
        color_2 = (0u).xxxx;
    }
    if (((flags_3 & FILL) == 0u)) {
        uint4 _e581 = color_2;
        float _e582 = ring;
        const uint _e583 = byte(_e582);
        const uint4 _e584 = scale_px(_e581, _e583);
        const Pixel _e585 = solid_pixel(_e584);
        const Pixel pixel_16 = _e585;
        return pixel_16;
    }
    uint4 _e586 = fill;
    uint _e587 = opacity;
    const uint4 _e588 = scale_px(_e586, _e587);
    uint4 _e589 = color_2;
    uint _e592 = color_2.w;
    const uint4 _e594 = scale_px(_e588, (255u - _e592));
    uint4 over = (_e589 + _e594);
    float _e598 = outside;
    if ((_e598 > 0.0)) {
        float _e601 = ring;
        float _e602 = outside;
        t_10 = (_e601 / _e602);
    }
    const float4 _e604 = to_unorm(_e588);
    const float4 _e605 = to_unorm(over);
    float _e606 = t_10;
    float _e608 = outside;
    float4 mixed = (lerp(_e604, _e605, _e606) * _e608);
    const uint4 _e610 = pack_premul(mixed);
    const Pixel _e611 = solid_pixel(_e610);
    const Pixel pixel_17 = _e611;
    return pixel_17;
}

VertexOutput_vs_main vs_main(uint vertex : SV_VertexID, Instance i)
{
    Varyings out_ = (Varyings)0;

    float2 corner_6 = float2(float((vertex & 1u)), float(((vertex >> 1u) & 1u)));
    float2 device_4 = lerp(i.bounds.xy, i.bounds.zw, corner_6);
    float2 _e18 = globals.origin;
    float2 _e22 = globals.size;
    float2 ndc = ((((device_4 - _e18) / _e22) * 2.0) - (1.0).xx);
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
    Varyings v = { float4(fragmentinput_fs_main.position_1.xyz, 1.0 / fragmentinput_fs_main.position_1.w), fragmentinput_fs_main.rect_1, fragmentinput_fs_main.rx_3, fragmentinput_fs_main.ry_3, fragmentinput_fs_main.m_5, fragmentinput_fs_main.t_12, fragmentinput_fs_main.color_4, fragmentinput_fs_main.p_13, fragmentinput_fs_main.q_4, fragmentinput_fs_main.ids_1 };
    const Pixel _e1 = shade(v);
    const Outputs outputs = ConstructOutputs(_e1.color, _e1.mask);
    return outputs;
}
