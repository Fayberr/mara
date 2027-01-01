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

struct GlassParams {
    float4 bounds;
    float4 view;
    float4 rect;
    float4 rx;
    float4 ry;
    float4 field;
    float4 size;
    float4 glass;
    float4 core;
};

struct Optics {
    float2 offset;
    float rim;
    int _end_pad_0;
};

struct Basis {
    float4 w;
    float4 d;
};

static const uint DATA_WIDTH = 1024u;
static const uint NONE = 4294967295u;
static const float TAU = 6.2831855;
static const int CURVE_EDGES = int(8);

cbuffer globals : register(b0) { Globals globals; }
Texture2D<float4> data_tex : register(t1);
Texture2D<float4> mask_atlas : register(t2);
Texture2D<float4> image_tex : register(t3);
Texture2D<float4> backdrop_tex : register(t4);
Texture2D<float4> field_tex : register(t5);
cbuffer params : register(b6) { GlassParams params; }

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
    uint v_9 = ((a * b) + 128u);
    return ((v_9 + (v_9 >> 8u)) >> 8u);
}

uint4 scale_px(uint4 p, uint a_1)
{
    uint4 v_10 = ((p * a_1) + (128u).xxxx);
    return ((v_10 + (v_10 >> (8u).xxxx)) >> (8u).xxxx);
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

bool same_shape(Shape a_2, Shape b_1)
{
    bool local_3 = (bool)0;
    bool local_4 = (bool)0;
    bool local_5 = (bool)0;

    if (all((a_2.rect == b_1.rect))) {
        local_3 = all((a_2.rx == b_1.rx));
    } else {
        local_3 = false;
    }
    bool _e13 = local_3;
    if (_e13) {
        local_4 = all((a_2.ry == b_1.ry));
    } else {
        local_4 = false;
    }
    bool _e21 = local_4;
    if (_e21) {
        local_5 = (a_2.smoothness == b_1.smoothness);
    } else {
        local_5 = false;
    }
    bool _e28 = local_5;
    return _e28;
}

bool is_rect(Shape s)
{
    bool local_6 = (bool)0;

    if (!(all((s.rx == (0.0).xxxx)))) {
        local_6 = all((s.ry == (0.0).xxxx));
    } else {
        local_6 = true;
    }
    bool _e15 = local_6;
    return _e15;
}

bool contains_shape(Shape a_3, Shape b_2)
{
    bool local_7 = (bool)0;
    bool local_8 = (bool)0;
    bool local_9 = (bool)0;

    const bool _e2 = same_shape(a_3, b_2);
    if (!(_e2)) {
        const bool _e6 = is_rect(a_3);
        if (_e6) {
            local_8 = all((a_3.rect.xy <= b_2.rect.xy));
        } else {
            local_8 = false;
        }
        bool _e16 = local_8;
        if (_e16) {
            local_9 = all(((a_3.rect.xy + a_3.rect.zw) >= (b_2.rect.xy + b_2.rect.zw)));
        } else {
            local_9 = false;
        }
        bool _e32 = local_9;
        local_7 = _e32;
    } else {
        local_7 = true;
    }
    bool _e34 = local_7;
    return _e34;
}

float half_plane(float distance_, float x, float y)
{
    float half_extent = (float)0;
    float tail = 0.0;
    bool local_10 = (bool)0;
    float twice_product = 0.0;

    float a_8 = max(x, y);
    float b_7 = min(x, y);
    if ((a_8 <= 1.7014117e38)) {
        half_extent = ((a_8 + b_7) * 0.5);
    } else {
        half_extent = ((a_8 * 0.5) + (b_7 * 0.5));
    }
    float _e16 = half_extent;
    float t_9 = (_e16 - abs(distance_));
    if (!((a_8 == 0.0))) {
        local_10 = (t_9 <= 0.0);
    } else {
        local_10 = true;
    }
    bool _e29 = local_10;
    if (_e29) {
        tail = 0.0;
    } else {
        if ((t_9 < b_7)) {
            if ((a_8 <= 1e18)) {
                twice_product = ((2.0 * a_8) * b_7);
            }
            float _e39 = twice_product;
            if ((_e39 >= 1.1754944e-38)) {
                float _e43 = twice_product;
                tail = ((t_9 * t_9) / _e43);
            } else {
                tail = ((0.5 * (t_9 / a_8)) * (t_9 / b_7));
            }
        } else {
            tail = ((t_9 - (b_7 * 0.5)) / a_8);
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

float2 corner_sign(int i_1)
{
    bool local_11 = (bool)0;

    if (!((i_1 == int(1)))) {
        local_11 = (i_1 == int(2));
    } else {
        local_11 = true;
    }
    bool _e9 = local_11;
    float sx = (_e9 ? 1.0 : -1.0);
    float sy = ((i_1 >= int(2)) ? 1.0 : -1.0);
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
    float u_1 = (a_4.x + ((from_y - a_4.y) * slope_1));
    float v_11 = (a_4.x + ((to_y - a_4.y) * slope_1));
    float lo_3 = min(u_1, v_11);
    float hi_5 = max(u_1, v_11);
    width = (clamp(lo_3, -0.5, 0.5) + 0.5);
    if (((hi_5 - lo_3) > 0.0001)) {
        float c_lo = clamp(lo_3, -0.5, 0.5);
        float c_hi = clamp(hi_5, -0.5, 0.5);
        float beyond = max((hi_5 - max(lo_3, 0.5)), 0.0);
        width = ((beyond + ((c_hi - c_lo) * ((0.5 * (c_lo + c_hi)) + 0.5))) / (hi_5 - lo_3));
    }
    float _e62 = width;
    return ((to_y - from_y) * _e62);
}

float turned_coverage(Shape s_1, float2 p_2, float4 m)
{
    bool local_12 = (bool)0;
    float2 last = (float2)0;
    float area = 0.0;
    int i_2 = int(0);
    float2 a_5 = (float2)0;
    float2 b_4 = (float2)0;
    int edges = (int)0;
    int final_point = (int)0;
    float4 t_1 = (float4)0;
    float step_ = (float)0;
    int n = (int)0;
    int n_1 = (int)0;
    float2 unit = (float2)0;
    bool local_13 = (bool)0;

    float2 half_ = (0.5 * float2((abs(m.x) + abs(m.z)), (abs(m.y) + abs(m.w))));
    float2 low = (s_1.rect.xy - p_2);
    float2 high = (low + s_1.rect.zw);
    float4 outside = float4(low.y, -(high.x), -(high.y), low.x);
    if (any((outside >= half_.yxyx))) {
        return 0.0;
    }
    bool4 cut_1 = (outside > -(half_.yxyx));
    bool4 round_ = ((s_1.rx > (0.0).xxxx) & (s_1.ry > (0.0).xxxx));
    float4 x_7 = (outside.wyyw + s_1.rx);
    float4 y_8 = (outside.xxzz + s_1.ry);
    float4 limit = (((s_1.rx * s_1.rx) * s_1.ry) * s_1.ry);
    if ((s_1.smoothness == 0.0)) {
        float4 ix = (max((x_7 - (half_.x).xxxx), (0.0).xxxx) * s_1.ry);
        float4 iy = (max((y_8 - (half_.y).xxxx), (0.0).xxxx) * s_1.rx);
        if (any((round_ & (((ix * ix) + (iy * iy)) > (limit * 1.00001))))) {
            return 0.0;
        }
    }
    float4 ox = max((x_7 + (half_.x).xxxx), (0.0).xxxx);
    float4 oy = max((y_8 + (half_.y).xxxx), (0.0).xxxx);
    bool4 within = ((round_ & (ox > (0.0).xxxx)) & (oy > (0.0).xxxx));
    bool4 curved = (within & (((((ox * ox) * s_1.ry) * s_1.ry) + (((oy * oy) * s_1.rx) * s_1.rx)) > limit));
    if (!(any(curved))) {
        float4 sides = (cut_1 ? (1.0).xxxx : (0.0).xxxx);
        float count_2 = dot(sides, (1.0).xxxx);
        if ((count_2 == 0.0)) {
            return 1.0;
        }
        if ((count_2 == 1.0)) {
            if (!(cut_1.x)) {
                local_12 = cut_1.z;
            } else {
                local_12 = true;
            }
            bool _e142 = local_12;
            float2 across = abs((_e142 ? m.yw : m.xz));
            const float _e148 = half_plane(dot(sides, outside), across.x, across.y);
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
            int _e455 = i_2;
            i_2 = asint(asuint(_e455) + asuint(int(1)));
        }
        loop_init = false;
        int _e190 = i_2;
        if ((_e190 < int(4))) {
        } else {
            break;
        }
        {
            int _e193 = i_2;
            const float2 _e194 = corner_sign(_e193);
            int _e198 = i_2;
            int _e201 = i_2;
            int _e204 = i_2;
            float2 r_3 = (round_[min(uint(_e204), 3u)] ? float2(s_1.rx[min(uint(_e198), 3u)], s_1.ry[min(uint(_e201), 3u)]) : (0.0).xx);
            float2 center_ = (((_e194 > (0.0).xx) ? high : low) - (_e194 * r_3));
            a_5 = float2(1.0, 0.0);
            b_4 = float2(0.0, 1.0);
            edges = int(0);
            final_point = int(0);
            int _e225 = i_2;
            if (round_[min(uint(_e225), 3u)]) {
                final_point = int(1);
            }
            int _e228 = i_2;
            if (within[min(uint(_e228), 3u)]) {
                int _e230 = i_2;
                int _e232 = i_2;
                float2 at_4 = float2(x_7[min(uint(_e230), 3u)], y_8[min(uint(_e232), 3u)]);
                float2 lo_4 = clamp(((at_4 - (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
                float2 hi_6 = clamp(((at_4 + (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
                if ((s_1.smoothness == 0.0)) {
                    float2 lo_other = sqrt((((1.0).xx - lo_4) * ((1.0).xx + lo_4))).yx;
                    float2 hi_other = sqrt((((1.0).xx - hi_6) * ((1.0).xx + hi_6))).yx;
                    a_5 = float2(min(hi_6.x, lo_other.x), max(lo_4.y, hi_other.y));
                    b_4 = float2(max(lo_4.x, hi_other.x), min(hi_6.y, lo_other.y));
                    float _e289 = b_4.y;
                    float _e291 = a_5.y;
                    if ((_e289 > _e291)) {
                        edges = CURVE_EDGES;
                    } else {
                        float2 _e294 = a_5;
                        b_4 = _e294;
                    }
                } else {
                    float4 goal = float4(hi_6.x, lo_4.y, lo_4.x, hi_6.y);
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
                    int _e392 = i_2;
                    int at_5 = (((_e392 & int(1)) == int(1)) ? asint(asuint(_e389) - asuint(_e390)) : _e388);
                    unit = float2(1.0, 0.0);
                    if ((at_5 > int(0))) {
                        int _e406 = final_point;
                        local_13 = (at_5 == _e406);
                    } else {
                        local_13 = false;
                    }
                    bool _e409 = local_13;
                    if (_e409) {
                        unit = float2(0.0, 1.0);
                    } else {
                        if ((at_5 > int(0))) {
                            float2 _e415 = a_5;
                            float2 _e416 = b_4;
                            int _e420 = edges;
                            unit = lerp(_e415, _e416, (float(asint(asuint(at_5) - asuint(int(1)))) / float(max(_e420, int(1)))));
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
                    float2 local_67 = (center_ + ((_e194 * r_3) * _e442));
                    float2 next = float2(dot(to_x, local_67), dot(to_y_1, local_67));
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
    bool local_14 = (bool)0;

    float2 a_9 = clamp(lo_1, (0.0).xx, (r).xx);
    float2 b_8 = clamp(hi_1, (0.0).xx, (r).xx);
    if (!((b_8.x <= a_9.x))) {
        local_14 = (b_8.y <= a_9.y);
    } else {
        local_14 = true;
    }
    bool _e21 = local_14;
    if (_e21) {
        return 0.0;
    }
    float from_x = clamp(sqrt(max(((r - b_8.y) * (r + b_8.y)), 0.0)), a_9.x, b_8.x);
    float to_x_1 = clamp(sqrt(max(((r - a_9.y) * (r + a_9.y)), 0.0)), a_9.x, b_8.x);
    float y_from = sqrt(max(((r - from_x) * (r + from_x)), 0.0));
    float y_to = sqrt(max(((r - to_x_1) * (r + to_x_1)), 0.0));
    float chord_1 = length(float2((to_x_1 - from_x), (y_to - y_from)));
    float angle_1 = (2.0 * asin(min((chord_1 / (2.0 * r)), 1.0)));
    float square = (angle_1 * angle_1);
    float segment = (((((0.5 * r) * r) * angle_1) * square) * ((0.16666667 - (square / 120.0)) + ((square * square) / 5040.0)));
    float between = (((to_x_1 - from_x) * (b_8.y - (0.5 * (y_from + y_to)))) - segment);
    return (max(between, 0.0) + ((b_8.x - to_x_1) * (b_8.y - a_9.y)));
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
    bool local_15 = (bool)0;
    bool local_16 = (bool)0;
    bool local_17 = (bool)0;
    bool local_18 = (bool)0;
    bool local_19 = (bool)0;
    bool local_20 = (bool)0;
    bool local_21 = (bool)0;
    bool local_22 = (bool)0;

    float l_3 = (p_4.x - s_2.rect.x);
    float t_10 = (p_4.y - s_2.rect.y);
    float r_4 = ((s_2.rect.x + s_2.rect.z) - p_4.x);
    float b_9 = ((s_2.rect.y + s_2.rect.w) - p_4.y);
    if ((l_3 < s_2.rx.x)) {
        local_15 = (t_10 < s_2.ry.x);
    } else {
        local_15 = false;
    }
    bool _e33 = local_15;
    if (_e33) {
        local_16 = ((s_2.rx.x * s_2.ry.x) > 0.0);
    } else {
        local_16 = false;
    }
    bool _e44 = local_16;
    if (_e44) {
        const Corner corner = ConstructCorner(int(0), (s_2.rx.x - l_3), (s_2.ry.x - t_10));
        return corner;
    }
    if ((r_4 < s_2.rx.y)) {
        local_17 = (t_10 < s_2.ry.y);
    } else {
        local_17 = false;
    }
    bool _e62 = local_17;
    if (_e62) {
        local_18 = ((s_2.rx.y * s_2.ry.y) > 0.0);
    } else {
        local_18 = false;
    }
    bool _e73 = local_18;
    if (_e73) {
        const Corner corner_1 = ConstructCorner(int(1), (s_2.rx.y - r_4), (s_2.ry.y - t_10));
        return corner_1;
    }
    if ((r_4 < s_2.rx.z)) {
        local_19 = (b_9 < s_2.ry.z);
    } else {
        local_19 = false;
    }
    bool _e91 = local_19;
    if (_e91) {
        local_20 = ((s_2.rx.z * s_2.ry.z) > 0.0);
    } else {
        local_20 = false;
    }
    bool _e102 = local_20;
    if (_e102) {
        const Corner corner_2 = ConstructCorner(int(2), (s_2.rx.z - r_4), (s_2.ry.z - b_9));
        return corner_2;
    }
    if ((l_3 < s_2.rx.w)) {
        local_21 = (b_9 < s_2.ry.w);
    } else {
        local_21 = false;
    }
    bool _e120 = local_21;
    if (_e120) {
        local_22 = ((s_2.rx.w * s_2.ry.w) > 0.0);
    } else {
        local_22 = false;
    }
    bool _e131 = local_22;
    if (_e131) {
        const Corner corner_3 = ConstructCorner(int(3), (s_2.rx.w - l_3), (s_2.ry.w - b_9));
        return corner_3;
    }
    const Corner corner_4 = ConstructCorner(int(-1), 0.0, 0.0);
    return corner_4;
}

float edge_coverage(Edge e, float4 m_1)
{
    bool local_23 = (bool)0;

    float x_8 = abs(((e.n.x * m_1.x) + (e.n.y * m_1.y)));
    float y_9 = abs(((e.n.x * m_1.z) + (e.n.y * m_1.w)));
    const float _e23 = half_plane(e.distance_, x_8, y_9);
    if (!((_e23 <= 0.0))) {
        local_23 = (_e23 >= 1.0);
    } else {
        local_23 = true;
    }
    bool _e32 = local_23;
    if (_e32) {
        return _e23;
    }
    float scale_1 = max(x_8, y_9);
    float chord_2 = (length(float2(x_8, y_9)) / max(scale_1, 1e-6));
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
    int i_3 = int(0);

    float rx_1 = s_3.rx[min(uint(c.i), 3u)];
    float ry_1 = s_3.ry[min(uint(c.i), 3u)];
    const float2 _e9 = corner_sign(c.i);
    float x_9 = c.x;
    float y_10 = c.y;
    float u_2 = (x_9 / rx_1);
    float v_12 = (y_10 / ry_1);
    const float _e15 = corner_control(s_3.smoothness);
    float sum_1 = (u_2 + v_12);
    if ((sum_1 > 0.0)) {
        t_3 = (v_12 / sum_1);
    }
    bool loop_init_3 = true;
    [loop] while(true) {
        if (!loop_init_3) {
            int _e54 = i_3;
            i_3 = asint(asuint(_e54) + asuint(int(1)));
        }
        loop_init_3 = false;
        int _e24 = i_3;
        if ((_e24 < int(5))) {
        } else {
            break;
        }
        {
            float _e27 = t_3;
            const float _e30 = cubic_axis((1.0 - _e27), _e15);
            float _e32 = t_3;
            const float _e33 = cubic_axis(_e32, _e15);
            float f = ((_e30 * u_2) - (_e33 * v_12));
            float _e36 = t_3;
            const float _e39 = cubic_tangent((1.0 - _e36), _e15);
            float _e42 = t_3;
            const float _e43 = cubic_tangent(_e42, _e15);
            float derivative = ((-(_e39) * u_2) - (_e43 * v_12));
            if ((derivative == 0.0)) {
                break;
            }
            float _e48 = t_3;
            t_3 = clamp((_e48 - (f / derivative)), 0.0, 1.0);
        }
    }
    float _e57 = t_3;
    const float _e58 = cubic_tangent(_e57, _e15);
    float dx = (-(_e58) * rx_1);
    float _e61 = t_3;
    const float _e64 = cubic_tangent((1.0 - _e61), _e15);
    float dy = (-(_e64) * ry_1);
    float len_1 = max(sqrt(((dx * dx) + (dy * dy))), 1.1754944e-38);
    float nx = (dy / len_1);
    float ny = (dx / len_1);
    float _e75 = t_3;
    const float _e76 = cubic_axis(_e75, _e15);
    float _e80 = t_3;
    const float _e83 = cubic_axis((1.0 - _e80), _e15);
    float d = (((x_9 - (_e76 * rx_1)) * nx) + ((y_10 - (_e83 * ry_1)) * ny));
    float _e98 = t_3;
    float second = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * _e98));
    float _e111 = t_3;
    float other = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * (1.0 - _e111)));
    float _e118 = t_3;
    const float _e121 = cubic_tangent((1.0 - _e118), _e15);
    float cross_ = (((dx * other) * ry_1) + (((_e121 * ry_1) * second) * rx_1));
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
    bool local_24 = (bool)0;
    bool local_25 = (bool)0;
    bool local_26 = (bool)0;
    bool local_27 = (bool)0;
    float cut = 0.0;
    int i_4 = int(0);

    if ((s_5.rect.z > 0.0)) {
        local_24 = (s_5.rect.w > 0.0);
    } else {
        local_24 = false;
    }
    bool _e14 = local_24;
    if (!(_e14)) {
        return 0.0;
    }
    if (!((m_2.y != 0.0))) {
        local_25 = (m_2.z != 0.0);
    } else {
        local_25 = true;
    }
    bool _e27 = local_25;
    if (_e27) {
        const float _e28 = turned_coverage(s_5, p_6, m_2);
        return _e28;
    }
    if (!((m_2.x == 0.0))) {
        local_26 = (m_2.w == 0.0);
    } else {
        local_26 = true;
    }
    bool _e39 = local_26;
    if (_e39) {
        return 0.0;
    }
    const float _e51 = overlap(p_6.x, abs(m_2.x), s_5.rect.x, (s_5.rect.x + s_5.rect.z));
    const float _e62 = overlap(p_6.y, abs(m_2.w), s_5.rect.y, (s_5.rect.y + s_5.rect.w));
    float limit_1 = (_e51 * _e62);
    if (!((limit_1 == 0.0))) {
        const bool _e69 = is_rect(s_5);
        local_27 = _e69;
    } else {
        local_27 = true;
    }
    bool _e71 = local_27;
    if (_e71) {
        return limit_1;
    }
    if ((s_5.smoothness == 0.0)) {
        float2 half_2 = (0.5 * abs(m_2.xw));
        float2 low_1 = (p_6 - s_5.rect.xy);
        float2 high_1 = (s_5.rect.zw - low_1);
        float4 x_10 = (s_5.rx - float4(low_1.x, high_1.x, high_1.x, low_1.x));
        float4 y_11 = (s_5.ry - float4(low_1.y, low_1.y, high_1.y, high_1.y));
        float4 far_x = (max((x_10 + (half_2.x).xxxx), (0.0).xxxx) * s_5.ry);
        float4 far_y = (max((y_11 + (half_2.y).xxxx), (0.0).xxxx) * s_5.rx);
        float4 edge_5 = (s_5.rx * s_5.ry);
        bool4 crossed = (((far_x > (0.0).xxxx) & (far_y > (0.0).xxxx)) & (((far_x * far_x) + (far_y * far_y)) > (edge_5 * edge_5)));
        if (!(any(crossed))) {
            return limit_1;
        }
        bool loop_init_4 = true;
        [loop] while(true) {
            if (!loop_init_4) {
                int _e168 = i_4;
                i_4 = asint(asuint(_e168) + asuint(int(1)));
            }
            loop_init_4 = false;
            int _e137 = i_4;
            if ((_e137 < int(4))) {
            } else {
                break;
            }
            {
                int _e140 = i_4;
                if (crossed[min(uint(_e140), 3u)]) {
                    int _e143 = i_4;
                    int _e146 = i_4;
                    float2 stretch = float2(1.0, (s_5.rx[min(uint(_e143), 3u)] / s_5.ry[min(uint(_e146), 3u)]));
                    int _e151 = i_4;
                    int _e153 = i_4;
                    float2 at_6 = float2(x_10[min(uint(_e151), 3u)], y_11[min(uint(_e153), 3u)]);
                    float _e156 = cut;
                    int _e162 = i_4;
                    const float _e164 = corner_cut(((at_6 - half_2) * stretch), ((at_6 + half_2) * stretch), s_5.rx[min(uint(_e162), 3u)]);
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
    uint i_5 = (uint)0;
    int n_2 = int(0);
    Shape own = (Shape)0;
    Shape limits = (Shape)0;
    Shape edge_1 = (Shape)0;
    bool has_edge = (bool)0;
    bool local_28 = (bool)0;
    bool local_29 = (bool)0;
    int relation = (int)0;
    bool local_30 = (bool)0;
    float2 areas = (float2)0;
    int k_2 = (int)0;
    Shape shape = (Shape)0;
    bool local_31 = (bool)0;
    bool needed = (bool)0;
    float c_1 = (float)0;
    bool local_32 = (bool)0;
    bool local_33 = (bool)0;
    bool local_34 = (bool)0;
    bool local_35 = (bool)0;
    float share = (float)0;
    bool local_36 = (bool)0;
    bool local_37 = (bool)0;

    held = drawn;
    holding = has_drawn;
    i_5 = head_index;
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
            uint _e14 = i_5;
            if ((_e14 == NONE)) {
                break;
            }
            uint _e17 = i_5;
            const float4 _e18 = data(_e17);
            uint kind = naga_f2u32(_e18.x);
            bool bounded = (_e18.z != 0.0);
            own = ConstructShape((0.0).xxxx, (0.0).xxxx, (0.0).xxxx, 0.0);
            if ((kind == 1u)) {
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
            if ((kind == 1u)) {
                if (!(!(bounded))) {
                    Shape _e73 = limits;
                    Shape _e74 = own;
                    const bool _e75 = contains_shape(_e73, _e74);
                    local_28 = _e75;
                } else {
                    local_28 = true;
                }
                bool _e77 = local_28;
                has_edge = _e77;
            } else {
                if ((kind == 0u)) {
                    local_29 = bounded;
                } else {
                    local_29 = false;
                }
                bool _e83 = local_29;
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
                local_30 = _e91;
            } else {
                local_30 = false;
            }
            bool _e93 = local_30;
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
                    if ((kind == 1u)) {
                        int _e117 = relation;
                        local_31 = (_e117 != int(1));
                    } else {
                        local_31 = false;
                    }
                    bool _e121 = local_31;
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
                        Shape at_7 = ConstructShape(float4(0.0, 0.0, _e132.zw), _e138, _e140, _e142);
                        float4 _e145 = shape.rect;
                        const float _e153 = shape_coverage(at_7, (p_7 - _e145.xy), float4(1.0, 0.0, 0.0, 1.0));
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
                    uint _e170 = i_5;
                    const float4 _e173 = data((_e170 + 1u));
                    float2 q_2 = floor(p_7);
                    c_1 = 0.0;
                    if ((q_2.x >= _e173.x)) {
                        local_32 = (q_2.y >= _e173.y);
                    } else {
                        local_32 = false;
                    }
                    bool _e185 = local_32;
                    if (_e185) {
                        local_33 = (q_2.x < _e173.z);
                    } else {
                        local_33 = false;
                    }
                    bool _e192 = local_33;
                    if (_e192) {
                        local_34 = (q_2.y < _e173.w);
                    } else {
                        local_34 = false;
                    }
                    bool _e199 = local_34;
                    if (_e199) {
                        uint _e200 = i_5;
                        const float4 _e203 = data((_e200 + 2u));
                        int2 uv = naga_f2i32((q_2 + _e203.xy));
                        float4 _e209 = mask_atlas.Load(int3(uv, int(0)));
                        c_1 = _e209.x;
                    }
                } else {
                    if ((kind == 3u)) {
                        c_1 = 0.0;
                    }
                }
                if (bounded) {
                    float4 b_10 = limits.rect;
                    const float _e222 = overlap((p_7.x - b_10.x), 1.0, 0.0, b_10.z);
                    const float _e229 = overlap((p_7.y - b_10.y), 1.0, 0.0, b_10.w);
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
                        local_35 = _e243;
                    } else {
                        local_35 = false;
                    }
                    bool _e245 = local_35;
                    if (_e245) {
                        Shape _e246 = edge_1;
                        held = _e246;
                        holding = true;
                    }
                } else {
                    float a_10 = areas.y;
                    share = 0.0;
                    if ((a_10 > 0.0)) {
                        float _e254 = c_1;
                        share = min((_e254 / a_10), 1.0);
                        int _e258 = relation;
                        if ((_e258 == int(3))) {
                            local_36 = (a_10 < 1.0);
                        } else {
                            local_36 = false;
                        }
                        bool _e266 = local_36;
                        if (_e266) {
                            float _e269 = c_1;
                            local_37 = (_e269 < 1.0);
                        } else {
                            local_37 = false;
                        }
                        bool _e273 = local_37;
                        if (_e273) {
                            float _e274 = c_1;
                            share = (min(_e274, a_10) / a_10);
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

    int low_2 = naga_f2i32(max(floor(lo_2), 0.0));
    int high_2 = max(asint(asuint(min(naga_f2i32(ceil(hi_2)), len)) - asuint(int(1))), low_2);
    int count_3 = asint(asuint(asint(asuint(high_2) - asuint(low_2))) + asuint(int(1)));
    if ((extend == 1u)) {
        k_3 = naga_mod(asint(asuint(i_6) - asuint(low_2)), count_3);
        int _e23 = k_3;
        if ((_e23 < int(0))) {
            int _e26 = k_3;
            k_3 = asint(asuint(_e26) + asuint(count_3));
        }
        int _e28 = k_3;
        return asint(asuint(_e28) + asuint(low_2));
    }
    if ((extend == 2u)) {
        k_4 = naga_mod(asint(asuint(i_6) - asuint(low_2)), asint(asuint(int(2)) * asuint(count_3)));
        int _e37 = k_4;
        if ((_e37 < int(0))) {
            int _e40 = k_4;
            k_4 = asint(asuint(_e40) + asuint(asint(asuint(int(2)) * asuint(count_3))));
        }
        int _e44 = k_4;
        int _e47 = k_4;
        return asint(asuint(low_2) + asuint(min(_e44, asint(asuint(asint(asuint(asint(asuint(int(2)) * asuint(count_3))) - asuint(_e47))) - asuint(int(1))))));
    }
    return clamp(i_6, low_2, high_2);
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
    float2 q_3 = (p_8 - (0.5).xx);
    float2 f_1 = floor(q_3);
    float2 uv_1 = (q_3 - f_1);
    int2 i_11 = naga_f2i32(clamp(f_1, (-100000000.0).xx, (100000000.0).xx));
    const float4 _e16 = image_fetch(l_1, i_11.x, i_11.y, extend_2);
    const float4 _e21 = image_fetch(l_1, asint(asuint(i_11.x) + asuint(int(1))), i_11.y, extend_2);
    const float4 _e26 = image_fetch(l_1, i_11.x, asint(asuint(i_11.y) + asuint(int(1))), extend_2);
    const float4 _e33 = image_fetch(l_1, asint(asuint(i_11.x) + asuint(int(1))), asint(asuint(i_11.y) + asuint(int(1))), extend_2);
    float4 top = (_e16 + ((_e21 - _e16) * uv_1.x));
    float4 bottom_1 = (_e26 + ((_e33 - _e26) * uv_1.x));
    return (top + ((bottom_1 - top) * uv_1.y));
}

uint4 image_sample(Sample r_1)
{
    float2 p_13 = r_1.p;
    int2 size_1 = r_1.size;
    float4 source_1 = r_1.source;
    uint2 extend_4 = r_1.extend;
    if (r_1.nearest) {
        const Level _e8 = image_level(r_1.offset, size_1, source_1, 0u);
        int2 i_12 = naga_f2i32(clamp(floor(p_13), (-100000000.0).xx, (100000000.0).xx));
        const float4 _e18 = image_fetch(_e8, i_12.x, i_12.y, extend_4);
        const uint4 _e19 = bytes(_e18);
        return _e19;
    }
    float level_2 = min(r_1.lod, float(r_1.levels));
    uint low_3 = naga_f2u32(level_2);
    float fraction = (level_2 - float(low_3));
    const Level _e28 = image_level(r_1.offset, size_1, source_1, low_3);
    const float4 _e34 = image_bilinear(_e28, (p_13 / (float((1u << low_3))).xx), extend_4);
    if ((fraction == 0.0)) {
        const uint4 _e37 = pack_premul(_e34);
        return _e37;
    }
    const Level _e41 = image_level(r_1.offset, size_1, source_1, (low_3 + 1u));
    const float4 _e47 = image_bilinear(_e41, (p_13 / (float((2u << low_3))).xx), extend_4);
    const uint4 _e51 = pack_premul((_e34 + ((_e47 - _e34) * fraction)));
    return _e51;
}

float bayer(int x_2, int y_3)
{
    uint v_4 = 0u;
    uint i_7 = 0u;

    uint ux = uint((x_2 & int(7)));
    uint uy = uint((y_3 & int(7)));
    uint xy = (ux ^ uy);
    bool loop_init_8 = true;
    [loop] while(true) {
        if (!loop_init_8) {
            uint _e40 = i_7;
            i_7 = (_e40 + 1u);
        }
        loop_init_8 = false;
        uint _e13 = i_7;
        if ((_e13 < 3u)) {
        } else {
            break;
        }
        {
            uint _e16 = v_4;
            uint _e17 = i_7;
            uint _e23 = i_7;
            v_4 = (_e16 | (((xy >> _e17) & 1u) << (5u - (2u * _e23))));
            uint _e28 = v_4;
            uint _e29 = i_7;
            uint _e35 = i_7;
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
    uint3 c_7 = naga_f2u32(((clamp(v_5.xyz, (0.0).xxx, (1.0).xxx) * 255.0) + (_e3).xxx));
    return uint4(min(c_7.x, _e5), min(c_7.y, _e5), min(c_7.z, _e5), _e5);
}

float cbrt(float v_6)
{
    return (float(sign(v_6)) * pow(abs(v_6), 0.33333334));
}

float to_linear1_(float c_2)
{
    float a_11 = abs(c_2);
    if ((a_11 <= 0.04045)) {
        return (c_2 / 12.92);
    }
    return (float(sign(c_2)) * pow(((a_11 + 0.055) / 1.055), 2.4));
}

float to_srgb1_(float c_3)
{
    float a_12 = abs(c_3);
    if ((a_12 <= 0.0031308)) {
        return (c_3 * 12.92);
    }
    return (float(sign(c_3)) * ((1.055 * pow(a_12, 0.41666666)) - 0.055));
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
    float a_13 = (((1.9779985 * _e15) - (2.4285922 * _e24)) + (0.4505937 * _e33));
    float bb = (((0.025904037 * _e15) + (0.78277177 * _e24)) - (0.80867577 * _e33));
    float chroma = length(float2(a_13, bb));
    if ((chroma < 1e-6)) {
        return float3(l_4, 0.0, 0.0);
    }
    h = (atan2(bb, a_13) * 57.295776);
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
    float a_14 = (lch.y * cos(h_1));
    float b_11 = (lch.y * sin(h_1));
    float l_5 = ((lch.x + (0.39633778 * a_14)) + (0.21580376 * b_11));
    float m_4 = ((lch.x - (0.105561346 * a_14)) - (0.06385417 * b_11));
    float s_8 = ((lch.x - (0.08948418 * a_14)) - (1.2914855 * b_11));
    float l3_ = ((l_5 * l_5) * l_5);
    float m3_ = ((m_4 * m_4) * m_4);
    float s3_ = ((s_8 * s_8) * s_8);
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
    bool local_38 = (bool)0;
    bool local_39 = (bool)0;
    float delta = (float)0;

    float wa = (a_6.w * (1.0 - u));
    float wb = (b_5.w * u);
    float sum_2 = (wa + wb);
    if ((sum_2 == 0.0)) {
        return (0.0).xxxx;
    }
    float left_1 = (wa / sum_2);
    float right_1 = (wb / sum_2);
    const float3 _e17 = to_oklch(a_6.xyz);
    p_9 = _e17;
    const float3 _e20 = to_oklch(b_5.xyz);
    q = _e20;
    float _e23 = p_9.y;
    if (!((_e23 == 0.0))) {
        local_38 = (left_1 == 0.0);
    } else {
        local_38 = true;
    }
    bool _e32 = local_38;
    if (_e32) {
        float _e35 = q.z;
        p_9.z = _e35;
    }
    float _e37 = q.y;
    if (!((_e37 == 0.0))) {
        local_39 = (right_1 == 0.0);
    } else {
        local_39 = true;
    }
    bool _e46 = local_39;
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
    return float4((clamp(_e89, (0.0).xxx, (1.0).xxx) * sum_2), sum_2);
}

bool is_finite(float v_7)
{
    return ((asuint(v_7) & 2147483647u) < 2139095040u);
}

float euclid(float v_8, float m_3)
{
    bool local_40 = (bool)0;
    bool local_41 = (bool)0;
    bool local_42 = (bool)0;
    bool local_43 = (bool)0;

    if (!(!((m_3 > 0.0)))) {
        const bool _e8 = is_finite(m_3);
        local_40 = !(_e8);
    } else {
        local_40 = true;
    }
    bool _e11 = local_40;
    if (!(_e11)) {
        const bool _e15 = is_finite(v_8);
        local_41 = !(_e15);
    } else {
        local_41 = true;
    }
    bool _e18 = local_41;
    if (_e18) {
        return 0.0;
    }
    float q_4 = floor((v_8 / m_3));
    const bool _e22 = is_finite(q_4);
    if (!(_e22)) {
        return 0.0;
    }
    float r_5 = (v_8 - (m_3 * q_4));
    const bool _e27 = is_finite(r_5);
    if (!(!(_e27))) {
        local_42 = (r_5 >= m_3);
    } else {
        local_42 = true;
    }
    bool _e34 = local_42;
    if (!(_e34)) {
        local_43 = (r_5 < 0.0);
    } else {
        local_43 = true;
    }
    bool _e41 = local_43;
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
    uint i_8 = 0u;
    bool local_44 = (bool)0;
    bool local_45 = (bool)0;
    float4 value = (float4)0;

    bool loop_init_9 = true;
    [loop] while(true) {
        if (!loop_init_9) {
            uint _e22 = i_8;
            i_8 = (_e22 + 1u);
        }
        loop_init_9 = false;
        uint _e8 = i_8;
        if ((_e8 < count)) {
        } else {
            break;
        }
        {
            uint _e10 = i_8;
            const float4 _e16 = data(((at_1 + (_e10 * 3u)) + 2u));
            if ((_e16.x <= t_4)) {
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
    if (!(!((delta_1 > 0.0)))) {
        const bool _e72 = is_finite(delta_1);
        local_44 = !(_e72);
    } else {
        local_44 = true;
    }
    bool _e75 = local_44;
    if (_e75) {
        const float4 _e78 = data((a_at + 1u));
        const uint4 _e79 = bytes(_e78);
        const GradSample gradsample_2 = ConstructGradSample(_e78, _e79, true);
        return gradsample_2;
    }
    float u_3 = ((t_4 - oa) / delta_1);
    const float4 _e84 = data(a_at);
    const float4 _e85 = data(b_at);
    if (!((u_3 == 0.0))) {
        local_45 = all((_e84 == _e85));
    } else {
        local_45 = true;
    }
    bool _e94 = local_45;
    if (_e94) {
        const float4 _e97 = data((a_at + 1u));
        const uint4 _e98 = bytes(_e97);
        const GradSample gradsample_3 = ConstructGradSample(_e97, _e98, true);
        return gradsample_3;
    }
    if ((space == 0u)) {
        float4 pa = float4((clamp(_e84.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e84.w, 0.0, 1.0)), clamp(_e84.w, 0.0, 1.0));
        float4 pb = float4((clamp(_e85.xyz, (0.0).xxx, (1.0).xxx) * clamp(_e85.w, 0.0, 1.0)), clamp(_e85.w, 0.0, 1.0));
        value = (pa + ((pb - pa) * u_3));
    } else {
        const float4 _e139 = mix_oklch(_e84, _e85, u_3);
        value = _e139;
    }
    float4 _e140 = value;
    const GradSample gradsample_4 = ConstructGradSample(_e140, (0u).xxxx, false);
    return gradsample_4;
}

float4 premul_stop(float4 c_5)
{
    float a_15 = clamp(c_5.w, 0.0, 1.0);
    return float4((clamp(c_5.xyz, (0.0).xxx, (1.0).xxx) * a_15), a_15);
}

uint4 gradient_color(uint at_2, float t_in, uint extend_3, uint space_1, uint count_1, float2 dt, int x_4, int y_5)
{
    bool local_46 = (bool)0;
    float4 sum = (0.0).xxxx;
    uint i_9 = 0u;
    bool local_47 = (bool)0;
    float phase = 0.0;
    bool local_48 = (bool)0;
    uint hi_4 = 0u;
    uint i_10 = 0u;
    uint l_2 = (uint)0;
    bool local_49 = (bool)0;
    bool local_50 = (bool)0;
    uint r_2 = (uint)0;
    bool local_51 = (bool)0;
    bool local_52 = (bool)0;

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
    float first = _e32.x;
    const float4 _e41 = data(((at_2 + ((count_1 - 1u) * 3u)) + 2u));
    float last_1 = _e41.x;
    float period = (last_1 - first);
    if (!(!((period > 0.0)))) {
        const bool _e50 = is_finite(period);
        local_46 = !(_e50);
    } else {
        local_46 = true;
    }
    bool _e53 = local_46;
    if (_e53) {
        const uint4 _e54 = bytes(_e19);
        return _e54;
    }
    float dx_1 = abs(dt.x);
    float dy_1 = abs(dt.y);
    float span = (0.5 * (dx_1 + dy_1));
    const bool _e62 = is_finite(span);
    if (!(_e62)) {
        const uint4 _e64 = bytes(_e19);
        return _e64;
    }
    if ((period <= (dx_1 + dy_1))) {
        bool loop_init_10 = true;
        [loop] while(true) {
            if (!loop_init_10) {
                uint _e124 = i_9;
                i_9 = (_e124 + 1u);
            }
            loop_init_10 = false;
            uint _e72 = i_9;
            if (((_e72 + 1u) < count_1)) {
            } else {
                break;
            }
            {
                uint _e76 = i_9;
                const float4 _e84 = data(((at_2 + ((_e76 + 1u) * 3u)) + 2u));
                uint _e86 = i_9;
                const float4 _e92 = data(((at_2 + (_e86 * 3u)) + 2u));
                float step_1 = max((_e84.x - _e92.x), 0.0);
                if ((step_1 > 0.0)) {
                    const bool _e101 = is_finite(step_1);
                    local_47 = _e101;
                } else {
                    local_47 = false;
                }
                bool _e103 = local_47;
                if (_e103) {
                    uint _e104 = i_9;
                    const float4 _e108 = data((at_2 + (_e104 * 3u)));
                    const float4 _e109 = premul_stop(_e108);
                    uint _e110 = i_9;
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
        const float _e136 = euclid((t_in - first), period);
        phase = _e136;
    } else {
        if ((period <= 1.7014117e38)) {
            float cycle = (2.0 * period);
            const float _e142 = euclid((t_in - first), cycle);
            phase = min(_e142, (cycle - _e142));
        }
    }
    float _e145 = phase;
    float tw = (first + _e145);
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
        local_48 = any((_e154 != _e160));
    } else {
        local_48 = false;
    }
    bool _e168 = local_48;
    if (_e168) {
        float _e169 = phase;
        if ((_e169 < span)) {
            float _e171 = phase;
            const float _e173 = half_plane(-(_e171), dx_1, dy_1);
            const float4 _e174 = premul_stop(_e160);
            const uint4 _e177 = pack_premul(lerp(_e174, _e147.value, _e173));
            return _e177;
        }
        float _e178 = phase;
        if (((period - _e178) < span)) {
            float _e181 = phase;
            const float _e183 = half_plane((_e181 - period), dx_1, dy_1);
            const float4 _e184 = premul_stop(_e154);
            const uint4 _e187 = pack_premul(lerp(_e184, _e147.value, _e183));
            return _e187;
        }
    }
    bool loop_init_11 = true;
    [loop] while(true) {
        if (!loop_init_11) {
            uint _e206 = i_10;
            i_10 = (_e206 + 1u);
        }
        loop_init_11 = false;
        uint _e192 = i_10;
        if ((_e192 < count_1)) {
        } else {
            break;
        }
        {
            uint _e194 = i_10;
            const float4 _e200 = data(((at_2 + (_e194 * 3u)) + 2u));
            if ((_e200.x <= tw)) {
                uint _e203 = i_10;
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
                    local_49 = (_e239.x == edge_6);
                } else {
                    local_49 = false;
                }
                bool _e243 = local_49;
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
                local_50 = any((_e251 != _e258));
            } else {
                local_50 = false;
            }
            bool _e269 = local_50;
            if (_e269) {
                const float _e271 = half_plane((edge_6 - tw), dx_1, dy_1);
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
                    local_51 = (_e306.x == edge_7);
                } else {
                    local_51 = false;
                }
                bool _e310 = local_51;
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
                local_52 = any((_e318 != _e323));
            } else {
                local_52 = false;
            }
            bool _e332 = local_52;
            if (_e332) {
                const float _e334 = half_plane((tw - edge_7), dx_1, dy_1);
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
    bool local_53 = (bool)0;
    bool local_54 = (bool)0;
    bool local_55 = (bool)0;
    bool local_56 = (bool)0;
    bool local_57 = (bool)0;
    float near = 0.0;
    float far = (float)0;
    float t_5 = (float)0;
    float2 slope = (0.0).xx;

    float dd = dot(g.xy, g.xy);
    float a_16 = (dd - (g.w * g.w));
    float size_2 = (dd + (g.w * g.w));
    float b_12 = (dot(q_1, g.xy) + (g.z * g.w));
    float c_8 = (dot(q_1, q_1) - (g.z * g.z));
    float disc = ((b_12 * b_12) - (a_16 * c_8));
    if ((size_2 > 0.0)) {
        const bool _e31 = is_finite(size_2);
        local_53 = _e31;
    } else {
        local_53 = false;
    }
    bool _e33 = local_53;
    if (_e33) {
        local_54 = (g.z >= 0.0);
    } else {
        local_54 = false;
    }
    bool _e40 = local_54;
    if (_e40) {
        local_55 = ((g.z + g.w) >= 0.0);
    } else {
        local_55 = false;
    }
    bool sound = local_55;
    if (!(!(sound))) {
        const bool _e54 = is_finite(disc);
        local_56 = !(_e54);
    } else {
        local_56 = true;
    }
    bool _e57 = local_56;
    if (!(_e57)) {
        local_57 = (disc < 0.0);
    } else {
        local_57 = true;
    }
    bool _e64 = local_57;
    if (_e64) {
        return (0.0).xxxx;
    }
    float root = sqrt(disc);
    float s_9 = (b_12 + ((b_12 < 0.0) ? -(root) : root));
    if ((s_9 != 0.0)) {
        near = (c_8 / s_9);
    }
    float _e78 = near;
    far = _e78;
    if ((abs(a_16) > (1e-6 * size_2))) {
        far = (s_9 / a_16);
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
    bool local_58 = (bool)0;
    bool local_59 = (bool)0;
    bool local_60 = (bool)0;
    bool local_61 = (bool)0;
    bool local_62 = (bool)0;
    bool local_63 = (bool)0;
    float angle = 0.0;
    bool local_64 = (bool)0;
    bool local_65 = (bool)0;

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
        float2 q_5 = float2((((_e24.x * p_10.x) + (_e24.z * p_10.y)) + _e27.x), (((_e24.y * p_10.x) + (_e24.w * p_10.y)) + _e27.y));
        if ((kind_1 != 4u)) {
            if ((kind_1 == 1u)) {
                float2 d_1 = (_e21.zw - _e21.xy);
                float len2_ = dot(d_1, d_1);
                if ((len2_ > 0.0)) {
                    const bool _e64 = is_finite(len2_);
                    local_58 = _e64;
                } else {
                    local_58 = false;
                }
                bool _e66 = local_58;
                if (_e66) {
                    t_6 = (dot((q_5 - _e21.xy), d_1) / len2_);
                    if ((naga_f2u32(_e10.y) != 0u)) {
                        dt_1 = (float2(dot(d_1, _e24.xy), dot(d_1, _e24.zw)) / (len2_).xx);
                    }
                }
            } else {
                if ((kind_1 == 2u)) {
                    float rx_2 = _e21.z;
                    float ry_2 = _e21.w;
                    if ((rx_2 > 0.0)) {
                        local_59 = (ry_2 > 0.0);
                    } else {
                        local_59 = false;
                    }
                    bool _e93 = local_59;
                    if (_e93) {
                        const bool _e96 = is_finite(rx_2);
                        local_60 = _e96;
                    } else {
                        local_60 = false;
                    }
                    bool _e98 = local_60;
                    if (_e98) {
                        const bool _e101 = is_finite(ry_2);
                        local_61 = _e101;
                    } else {
                        local_61 = false;
                    }
                    bool valid = local_61;
                    if (valid) {
                        float2 d_2 = (q_5 - _e21.xy);
                        if ((rx_2 == ry_2)) {
                            t_6 = (length(d_2) / rx_2);
                        } else {
                            t_6 = length((d_2 / float2(rx_2, ry_2)));
                        }
                        if ((naga_f2u32(_e10.y) != 0u)) {
                            float _e118 = t_6;
                            local_62 = (_e118 > 0.0);
                        } else {
                            local_62 = false;
                        }
                        bool _e122 = local_62;
                        if (_e122) {
                            float _e125 = t_6;
                            const bool _e126 = is_finite(_e125);
                            local_63 = _e126;
                        } else {
                            local_63 = false;
                        }
                        bool _e128 = local_63;
                        if (_e128) {
                            float2 u_4 = (d_2 / float2(rx_2, ry_2));
                            float _e131 = t_6;
                            float2 g_2 = ((u_4 / (_e131).xx) / float2(rx_2, ry_2));
                            dt_1 = float2(dot(g_2, _e24.xy), dot(g_2, _e24.zw));
                        }
                    }
                } else {
                    if ((kind_1 == 5u)) {
                        const float4 _e143 = two_circles(_e21, q_5);
                        if ((_e143.w == 0.0)) {
                            return (0u).xxxx;
                        }
                        t_6 = _e143.x;
                        dt_1 = float2(dot(_e143.yz, _e24.xy), dot(_e143.yz, _e24.zw));
                    } else {
                        float2 d_3 = (q_5 - _e21.xy);
                        if (!((d_3.x != 0.0))) {
                            local_64 = (d_3.y != 0.0);
                        } else {
                            local_64 = true;
                        }
                        bool _e171 = local_64;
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
                                local_65 = _e191;
                            } else {
                                local_65 = false;
                            }
                            bool _e193 = local_65;
                            if (_e193) {
                                float scale_2 = (1.0 / (TAU * len2_1));
                                float2 g_3 = float2((-(d_3.y) * scale_2), (d_3.x * scale_2));
                                dt_1 = float2(dot(g_3, _e24.xy), dot(g_3, _e24.zw));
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
        request.p = q_5;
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

    float4 rect = float4((s_7.rect.x + w.w), (s_7.rect.y + w.x), ((s_7.rect.z - w.w) - w.y), ((s_7.rect.w - w.x) - w.z));
    rx = max((s_7.rx - float4(w.w, w.y, w.y, w.w)), (0.0).xxxx);
    ry = max((s_7.ry - float4(w.x, w.x, w.z, w.z)), (0.0).xxxx);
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
    const Shape shape_1 = ConstructShape(rect, _e120, _e121, s_7.smoothness);
    return shape_1;
}

uint4 view_clamped(int x_5, int y_6)
{
    float4 _e4 = params.view;
    int2 origin_1 = naga_f2i32(_e4.xy);
    float4 _e9 = params.view;
    int2 size_3 = naga_f2i32(_e9.zw);
    int2 at_8 = clamp(asint(asuint(int2(x_5, y_6)) - asuint(origin_1)), (int(0)).xx, asint(asuint(size_3) - asuint((int(1)).xx)));
    float4 _e22 = backdrop_tex.Load(int3(at_8, int(0)));
    const uint4 _e23 = bytes(_e22);
    return _e23;
}

uint4 mix8_(uint4 a_7, uint4 b_6, uint t_7)
{
    uint tt = min(t_7, 256u);
    return ((((a_7 * (256u - tt)) + (b_6 * tt)) + (128u).xxxx) >> (8u).xxxx);
}

uint2 naga_f2u32(float2 value) {
    return uint2(clamp(value, 0.0, 4294967000.0));
}

uint4 sample_view(float2 p_11)
{
    float2 q_6 = (p_11 - (0.5).xx);
    float2 f_2 = floor(q_6);
    int2 i_13 = naga_f2i32(f_2);
    uint2 frac_ = naga_f2u32((((q_6 - f_2) * 256.0) + (0.5).xx));
    const uint4 _e15 = view_clamped(i_13.x, i_13.y);
    const uint4 _e20 = view_clamped(asint(asuint(i_13.x) + asuint(int(1))), i_13.y);
    const uint4 _e25 = view_clamped(i_13.x, asint(asuint(i_13.y) + asuint(int(1))));
    const uint4 _e32 = view_clamped(asint(asuint(i_13.x) + asuint(int(1))), asint(asuint(i_13.y) + asuint(int(1))));
    const uint4 _e34 = mix8_(_e15, _e20, frac_.x);
    const uint4 _e36 = mix8_(_e25, _e32, frac_.x);
    const uint4 _e38 = mix8_(_e34, _e36, frac_.y);
    return _e38;
}

Basis ConstructBasis(float4 arg0, float4 arg1) {
    Basis ret = (Basis)0;
    ret.w = arg0;
    ret.d = arg1;
    return ret;
}

Basis cubic_basis(float t_8)
{
    float a_17 = (1.0 - t_8);
    float4 w_1 = float4((((a_17 * a_17) * a_17) / 6.0), (((4.0 - ((6.0 * t_8) * t_8)) + (((3.0 * t_8) * t_8) * t_8)) / 6.0), (((4.0 - ((6.0 * a_17) * a_17)) + (((3.0 * a_17) * a_17) * a_17)) / 6.0), (((t_8 * t_8) * t_8) / 6.0));
    float4 d_4 = float4(((-0.5 * a_17) * a_17), ((-2.0 * t_8) + ((1.5 * t_8) * t_8)), ((2.0 * a_17) - ((1.5 * a_17) * a_17)), ((0.5 * t_8) * t_8));
    const Basis basis = ConstructBasis(w_1, d_4);
    return basis;
}

Optics ConstructOptics(float2 arg0, float arg1) {
    Optics ret = (Optics)0;
    ret.offset = arg0;
    ret.rim = arg1;
    return ret;
}

Optics optics(float2 p_12)
{
    float depth = 0.0;
    float gx = 0.0;
    float gy = 0.0;
    int j = int(0);
    int k_6 = (int)0;

    float step_2 = params.field.z;
    float width_2 = params.field.w;
    if ((width_2 <= 0.0)) {
        const Optics optics_1 = ConstructOptics((0.0).xx, 0.0);
        return optics_1;
    }
    float4 _e17 = params.field;
    float2 at_9 = ((p_12 - _e17.xy) / (step_2).xx);
    float2 base = floor(at_9);
    const Basis _e26 = cubic_basis((at_9.x - base.x));
    const Basis _e30 = cubic_basis((at_9.y - base.y));
    int2 i_14 = naga_f2i32(base);
    float4 _e34 = params.size;
    int2 limit_2 = asint(asuint(naga_f2i32(_e34.xy)) - asuint((int(1)).xx));
    bool loop_init_12 = true;
    [loop] while(true) {
        if (!loop_init_12) {
            int _e110 = j;
            j = asint(asuint(_e110) + asuint(int(1)));
        }
        loop_init_12 = false;
        int _e48 = j;
        if ((_e48 < int(4))) {
        } else {
            break;
        }
        {
            int _e52 = j;
            int row = clamp(asint(asuint(asint(asuint(i_14.y) + asuint(_e52))) - asuint(int(1))), int(0), limit_2.y);
            k_6 = int(0);
            bool loop_init_13 = true;
            [loop] while(true) {
                if (!loop_init_13) {
                    int _e107 = k_6;
                    k_6 = asint(asuint(_e107) + asuint(int(1)));
                }
                loop_init_13 = false;
                int _e61 = k_6;
                if ((_e61 < int(4))) {
                } else {
                    break;
                }
                {
                    int _e65 = k_6;
                    int col = clamp(asint(asuint(asint(asuint(i_14.x) + asuint(_e65))) - asuint(int(1))), int(0), limit_2.x);
                    float4 _e75 = field_tex.Load(int3(int2(col, row), int(0)));
                    float v_13 = _e75.x;
                    float _e77 = depth;
                    int _e79 = k_6;
                    int _e83 = j;
                    depth = (_e77 + ((v_13 * _e26.w[min(uint(_e79), 3u)]) * _e30.w[min(uint(_e83), 3u)]));
                    float _e87 = gx;
                    int _e89 = k_6;
                    int _e93 = j;
                    gx = (_e87 + ((v_13 * _e26.d[min(uint(_e89), 3u)]) * _e30.w[min(uint(_e93), 3u)]));
                    float _e97 = gy;
                    int _e99 = k_6;
                    int _e103 = j;
                    gy = (_e97 + ((v_13 * _e26.w[min(uint(_e99), 3u)]) * _e30.d[min(uint(_e103), 3u)]));
                }
            }
        }
    }
    float _e113 = depth;
    depth = clamp((_e113 / width_2), 0.0, 1.0);
    float _e118 = gx;
    gx = (_e118 / step_2);
    float _e120 = gy;
    gy = (_e120 / step_2);
    float _e122 = gx;
    float _e123 = gx;
    float _e125 = gy;
    float _e126 = gy;
    float gradient = min(sqrt(((_e122 * _e123) + (_e125 * _e126))), 1.0);
    float _e132 = depth;
    float _e133 = depth;
    float _e135 = depth;
    float easing = (1.0 - ((_e132 * _e133) * (3.0 - (2.0 * _e135))));
    float bevel = ((0.96 * easing) * gradient);
    float cos_i = sqrt((1.0 - (bevel * bevel)));
    float k_7 = (sqrt((1.0 - (((0.6666667 * 0.6666667) * bevel) * bevel))) - (0.6666667 * cos_i));
    float bend_1 = (((k_7 * (0.96 * easing)) / (0.6666667 + (k_7 * cos_i))) * min((width_2 / (4.0 * step_2)), 1.0));
    float _e171 = gx;
    float _e174 = gy;
    float direction = clamp(((0.55 * _e171) + (0.83 * _e174)), -1.0, 1.0);
    float _e181 = depth;
    float shallow = (1.0 - _e181);
    float rim_1 = ((((shallow * shallow) * shallow) * shallow) * (0.08 + (0.5 * max(direction, 0.0))));
    float _e194 = depth;
    float inner = max((1.0 - abs(((_e194 - 0.71) / 0.27))), 0.0);
    float reflected = ((inner * inner) * (0.045 + (0.11 * max(-(direction), 0.0))));
    float _e213 = gx;
    float _e215 = gy;
    float _e222 = params.glass.z;
    const Optics optics_2 = ConstructOptics(float2((_e213 * bend_1), (_e215 * bend_1)), (((rim_1 + reflected) * _e222) * gradient));
    return optics_2;
}

int grain(int x_6, int y_7)
{
    uint hash = (uint)0;

    hash = ((asuint(x_6) * 2654435769u) ^ (asuint(y_7) * 2246822507u));
    uint _e10 = hash;
    uint _e11 = hash;
    hash = ((_e10 ^ (_e11 >> 16u)) * 2146121005u);
    uint _e17 = hash;
    float _e26 = params.glass.w;
    float v_14 = ((float((_e17 >> 24u)) - 127.5) * clamp(_e26, 0.0, 1.0));
    return naga_f2i32((float(sign(v_14)) * floor((abs(v_14) + 0.5))));
}

uint4 illuminate(uint4 px_1, uint rim, int noise_)
{
    bool local_66 = (bool)0;
    int g_1 = (int)0;
    int3 c_6 = (int3)0;

    if ((rim == 0u)) {
        local_66 = (noise_ == int(0));
    } else {
        local_66 = false;
    }
    bool _e10 = local_66;
    if (_e10) {
        return px_1;
    }
    int a_18 = int(px_1.w);
    g_1 = noise_;
    if ((a_18 != int(255))) {
        g_1 = naga_div(asint(asuint(noise_) * asuint(a_18)), int(255));
    }
    c_6 = int3(px_1.xyz);
    if ((rim != 0u)) {
        uint3 v0_ = min(px_1.xyz, (px_1.w).xxx);
        const uint _e31 = mul255_((px_1.w - v0_.x), rim);
        const uint _e35 = mul255_((px_1.w - v0_.y), rim);
        const uint _e39 = mul255_((px_1.w - v0_.z), rim);
        uint3 lift = uint3(_e31, _e35, _e39);
        c_6 = int3((v0_ + lift));
    }
    int3 _e43 = c_6;
    int _e44 = g_1;
    c_6 = clamp(asint(asuint(_e43) + asuint((_e44).xxx)), (int(0)).xxx, (a_18).xxx);
    int3 _e51 = c_6;
    return uint4(uint3(_e51), px_1.w);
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
    bool local = (bool)0;
    bool local_1 = (bool)0;
    bool local_2 = (bool)0;
    uint coverage = 255u;
    uint4 px = (uint4)0;

    float2 _e4 = globals.origin;
    float2 p_14 = (position.xy + _e4);
    int2 pixel_1 = naga_f2i32(floor(p_14));
    float4 core = params.core;
    if ((p_14.x >= core.x)) {
        local = (p_14.y >= core.y);
    } else {
        local = false;
    }
    bool _e20 = local;
    if (_e20) {
        local_1 = (p_14.x < core.z);
    } else {
        local_1 = false;
    }
    bool _e27 = local_1;
    if (_e27) {
        local_2 = (p_14.y < core.w);
    } else {
        local_2 = false;
    }
    bool _e34 = local_2;
    if (_e34) {
        const uint4 _e37 = view_clamped(pixel_1.x, pixel_1.y);
        const int _e41 = grain(pixel_1.x, pixel_1.y);
        const uint4 _e42 = illuminate(_e37, 0u, _e41);
        const float4 _e43 = to_unorm(_e42);
        return _e43;
    }
    float _e49 = params.size.z;
    if ((_e49 == 0.0)) {
        float4 _e54 = params.rect;
        float4 _e57 = params.rx;
        float4 _e60 = params.ry;
        float _e64 = params.size.w;
        Shape s_10 = ConstructShape(_e54, _e57, _e60, _e64);
        const float _e71 = shape_coverage(s_10, p_14, float4(1.0, 0.0, 0.0, 1.0));
        const uint _e72 = byte(_e71);
        coverage = _e72;
    }
    uint _e73 = coverage;
    if ((_e73 == 0u)) {
        return (0.0).xxxx;
    }
    const Optics _e78 = optics(p_14);
    float2 q_7 = float2((float2(sign(_e78.offset)) * floor(((abs(_e78.offset) * 32767.0) + (0.5).xx))));
    const uint _e92 = byte(_e78.rim);
    if (all((q_7 == (0.0).xx))) {
        const uint4 _e100 = view_clamped(pixel_1.x, pixel_1.y);
        px = _e100;
    } else {
        float2 d_5 = (q_7 * 3.051851e-5);
        float refraction = params.glass.x;
        const uint4 _e109 = sample_view((p_14 + (d_5 * refraction)));
        px = _e109;
        float dispersion = params.glass.y;
        if ((dispersion != 0.0)) {
            const uint4 _e119 = sample_view((p_14 + (d_5 * (refraction - dispersion))));
            const uint4 _e123 = sample_view((p_14 + (d_5 * (refraction + dispersion))));
            uint _e126 = px.w;
            uint _e129 = px.y;
            uint _e132 = px.w;
            uint _e135 = px.w;
            px = uint4(min(_e119.x, _e126), _e129, min(_e123.z, _e132), _e135);
        }
    }
    uint4 _e137 = px;
    const int _e140 = grain(pixel_1.x, pixel_1.y);
    const uint4 _e141 = illuminate(_e137, _e92, _e140);
    px = _e141;
    uint _e142 = coverage;
    if ((_e142 != 255u)) {
        uint4 _e145 = px;
        uint _e146 = coverage;
        const uint4 _e147 = scale_px(_e145, _e146);
        px = _e147;
    }
    uint4 _e148 = px;
    const float4 _e149 = to_unorm(_e148);
    return _e149;
}
