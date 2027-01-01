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

struct Effect {
    float4 bounds;
    float4 source;
    float4 second;
    uint4 ids;
    float4 args;
    float4 color;
    float4 weights[32];
};

static const uint DATA_WIDTH = 1024u;
static const uint NONE = 4294967295u;
static const float TAU = 6.2831855;
static const int CURVE_EDGES = int(8);
static const uint COPY = 0u;
static const uint DOWNSAMPLE = 1u;
static const uint BLUR = 2u;
static const uint RESTORE = 3u;
static const uint COLOR = 4u;
static const uint ALPHA = 5u;
static const uint DROP_SHADOW = 6u;
static const uint MATRIX = 7u;

cbuffer globals : register(b0) { Globals globals; }
Texture2D<float4> data_tex : register(t1);
Texture2D<float4> mask_atlas : register(t2);
Texture2D<float4> image_tex : register(t3);
Texture2D<float4> source_tex : register(t4);
Texture2D<float4> second_tex : register(t5);
cbuffer params : register(b6) { Effect params; }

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
    uint v_11 = ((a * b) + 128u);
    return ((v_11 + (v_11 >> 8u)) >> 8u);
}

uint4 scale_px(uint4 p, uint a_1)
{
    uint4 v_12 = ((p * a_1) + (128u).xxxx);
    return ((v_12 + (v_12 >> (8u).xxxx)) >> (8u).xxxx);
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
    float t_7 = (_e16 - abs(distance_));
    if (!((a_7 == 0.0))) {
        local_7 = (t_7 <= 0.0);
    } else {
        local_7 = true;
    }
    bool _e29 = local_7;
    if (_e29) {
        tail = 0.0;
    } else {
        if ((t_7 < b_6)) {
            if ((a_7 <= 1e18)) {
                twice_product = ((2.0 * a_7) * b_6);
            }
            float _e39 = twice_product;
            if ((_e39 >= 1.1754944e-38)) {
                float _e43 = twice_product;
                tail = ((t_7 * t_7) / _e43);
            } else {
                tail = ((0.5 * (t_7 / a_7)) * (t_7 / b_6));
            }
        } else {
            tail = ((t_7 - (b_6 * 0.5)) / a_7);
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
    bool local_8 = (bool)0;

    if (!((i_1 == int(1)))) {
        local_8 = (i_1 == int(2));
    } else {
        local_8 = true;
    }
    bool _e9 = local_8;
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
    float v_13 = (a_4.x + ((to_y - a_4.y) * slope_1));
    float lo_3 = min(u_1, v_13);
    float hi_5 = max(u_1, v_13);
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
    bool local_9 = (bool)0;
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
    bool local_10 = (bool)0;

    float2 half_ = (0.5 * float2((abs(m.x) + abs(m.z)), (abs(m.y) + abs(m.w))));
    float2 low = (s_1.rect.xy - p_2);
    float2 high = (low + s_1.rect.zw);
    float4 outside = float4(low.y, -(high.x), -(high.y), low.x);
    if (any((outside >= half_.yxyx))) {
        return 0.0;
    }
    bool4 cut_1 = (outside > -(half_.yxyx));
    bool4 round_ = ((s_1.rx > (0.0).xxxx) & (s_1.ry > (0.0).xxxx));
    float4 x_6 = (outside.wyyw + s_1.rx);
    float4 y_7 = (outside.xxzz + s_1.ry);
    float4 limit = (((s_1.rx * s_1.rx) * s_1.ry) * s_1.ry);
    if ((s_1.smoothness == 0.0)) {
        float4 ix = (max((x_6 - (half_.x).xxxx), (0.0).xxxx) * s_1.ry);
        float4 iy = (max((y_7 - (half_.y).xxxx), (0.0).xxxx) * s_1.rx);
        if (any((round_ & (((ix * ix) + (iy * iy)) > (limit * 1.00001))))) {
            return 0.0;
        }
    }
    float4 ox = max((x_6 + (half_.x).xxxx), (0.0).xxxx);
    float4 oy = max((y_7 + (half_.y).xxxx), (0.0).xxxx);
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
                local_9 = cut_1.z;
            } else {
                local_9 = true;
            }
            bool _e142 = local_9;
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
                float2 at_5 = float2(x_6[min(uint(_e230), 3u)], y_7[min(uint(_e232), 3u)]);
                float2 lo_4 = clamp(((at_5 - (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
                float2 hi_6 = clamp(((at_5 + (1.25 * half_)) / r_3), (0.0).xx, (1.0).xx);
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
                    int at_6 = (((_e392 & int(1)) == int(1)) ? asint(asuint(_e389) - asuint(_e390)) : _e388);
                    unit = float2(1.0, 0.0);
                    if ((at_6 > int(0))) {
                        int _e406 = final_point;
                        local_10 = (at_6 == _e406);
                    } else {
                        local_10 = false;
                    }
                    bool _e409 = local_10;
                    if (_e409) {
                        unit = float2(0.0, 1.0);
                    } else {
                        if ((at_6 > int(0))) {
                            float2 _e415 = a_5;
                            float2 _e416 = b_4;
                            int _e420 = edges;
                            unit = lerp(_e415, _e416, (float(asint(asuint(at_6) - asuint(int(1)))) / float(max(_e420, int(1)))));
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
                    float2 local_66 = (center_ + ((_e194 * r_3) * _e442));
                    float2 next = float2(dot(to_x, local_66), dot(to_y_1, local_66));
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
    float t_8 = (p_4.y - s_2.rect.y);
    float r_4 = ((s_2.rect.x + s_2.rect.z) - p_4.x);
    float b_8 = ((s_2.rect.y + s_2.rect.w) - p_4.y);
    if ((l_3 < s_2.rx.x)) {
        local_12 = (t_8 < s_2.ry.x);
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
        const Corner corner = ConstructCorner(int(0), (s_2.rx.x - l_3), (s_2.ry.x - t_8));
        return corner;
    }
    if ((r_4 < s_2.rx.y)) {
        local_14 = (t_8 < s_2.ry.y);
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
        const Corner corner_1 = ConstructCorner(int(1), (s_2.rx.y - r_4), (s_2.ry.y - t_8));
        return corner_1;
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
        const Corner corner_2 = ConstructCorner(int(2), (s_2.rx.z - r_4), (s_2.ry.z - b_8));
        return corner_2;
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
        const Corner corner_3 = ConstructCorner(int(3), (s_2.rx.w - l_3), (s_2.ry.w - b_8));
        return corner_3;
    }
    const Corner corner_4 = ConstructCorner(int(-1), 0.0, 0.0);
    return corner_4;
}

float edge_coverage(Edge e, float4 m_1)
{
    bool local_20 = (bool)0;

    float x_7 = abs(((e.n.x * m_1.x) + (e.n.y * m_1.y)));
    float y_8 = abs(((e.n.x * m_1.z) + (e.n.y * m_1.w)));
    const float _e23 = half_plane(e.distance_, x_7, y_8);
    if (!((_e23 <= 0.0))) {
        local_20 = (_e23 >= 1.0);
    } else {
        local_20 = true;
    }
    bool _e32 = local_20;
    if (_e32) {
        return _e23;
    }
    float scale_1 = max(x_7, y_8);
    float chord_2 = (length(float2(x_7, y_8)) / max(scale_1, 1e-6));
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
    float x_8 = c.x;
    float y_9 = c.y;
    float u_2 = (x_8 / rx_1);
    float v_14 = (y_9 / ry_1);
    const float _e15 = corner_control(s_3.smoothness);
    float sum_3 = (u_2 + v_14);
    if ((sum_3 > 0.0)) {
        t_3 = (v_14 / sum_3);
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
            float f = ((_e30 * u_2) - (_e33 * v_14));
            float _e36 = t_3;
            const float _e39 = cubic_tangent((1.0 - _e36), _e15);
            float _e42 = t_3;
            const float _e43 = cubic_tangent(_e42, _e15);
            float derivative = ((-(_e39) * u_2) - (_e43 * v_14));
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
    float d = (((x_8 - (_e76 * rx_1)) * nx) + ((y_9 - (_e83 * ry_1)) * ny));
    float _e98 = t_3;
    float second_2 = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * _e98));
    float _e111 = t_3;
    float other = (((6.0 * _e15) - 6.0) + ((2.0 * (6.0 - (9.0 * _e15))) * (1.0 - _e111)));
    float _e118 = t_3;
    const float _e121 = cubic_tangent((1.0 - _e118), _e15);
    float cross_ = (((dx * other) * ry_1) + (((_e121 * ry_1) * second_2) * rx_1));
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
    int i_4 = int(0);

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
        float4 y_10 = (s_5.ry - float4(low_1.y, low_1.y, high_1.y, high_1.y));
        float4 far_x = (max((x_9 + (half_2.x).xxxx), (0.0).xxxx) * s_5.ry);
        float4 far_y = (max((y_10 + (half_2.y).xxxx), (0.0).xxxx) * s_5.rx);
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
                    float2 at_7 = float2(x_9[min(uint(_e151), 3u)], y_10[min(uint(_e153), 3u)]);
                    float _e156 = cut;
                    int _e162 = i_4;
                    const float _e164 = corner_cut(((at_7 - half_2) * stretch), ((at_7 + half_2) * stretch), s_5.rx[min(uint(_e162), 3u)]);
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
                    local_25 = _e75;
                } else {
                    local_25 = true;
                }
                bool _e77 = local_25;
                has_edge = _e77;
            } else {
                if ((kind == 0u)) {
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
                    if ((kind == 1u)) {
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
                        Shape at_8 = ConstructShape(float4(0.0, 0.0, _e132.zw), _e138, _e140, _e142);
                        float4 _e145 = shape.rect;
                        const float _e153 = shape_coverage(at_8, (p_7 - _e145.xy), float4(1.0, 0.0, 0.0, 1.0));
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
                        local_29 = (q_2.y >= _e173.y);
                    } else {
                        local_29 = false;
                    }
                    bool _e185 = local_29;
                    if (_e185) {
                        local_30 = (q_2.x < _e173.z);
                    } else {
                        local_30 = false;
                    }
                    bool _e192 = local_30;
                    if (_e192) {
                        local_31 = (q_2.y < _e173.w);
                    } else {
                        local_31 = false;
                    }
                    bool _e199 = local_31;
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
    uint low_3 = naga_f2u32(level_2);
    float fraction = (level_2 - float(low_3));
    const Level _e28 = image_level(r_1.offset, size_1, source_1, low_3);
    const float4 _e34 = image_bilinear(_e28, (p_12 / (float((1u << low_3))).xx), extend_4);
    if ((fraction == 0.0)) {
        const uint4 _e37 = pack_premul(_e34);
        return _e37;
    }
    const Level _e41 = image_level(r_1.offset, size_1, source_1, (low_3 + 1u));
    const float4 _e47 = image_bilinear(_e41, (p_12 / (float((2u << low_3))).xx), extend_4);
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
    uint3 c_8 = naga_f2u32(((clamp(v_5.xyz, (0.0).xxx, (1.0).xxx) * 255.0) + (_e3).xxx));
    return uint4(min(c_8.x, _e5), min(c_8.y, _e5), min(c_8.z, _e5), _e5);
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
    float b_10 = (lch.y * sin(h_1));
    float l_5 = ((lch.x + (0.39633778 * a_13)) + (0.21580376 * b_10));
    float m_5 = ((lch.x - (0.105561346 * a_13)) - (0.06385417 * b_10));
    float s_8 = ((lch.x - (0.08948418 * a_13)) - (1.2914855 * b_10));
    float l3_ = ((l_5 * l_5) * l_5);
    float m3_ = ((m_5 * m_5) * m_5);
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
    bool local_35 = (bool)0;
    bool local_36 = (bool)0;
    float delta = (float)0;

    float wa = (a_6.w * (1.0 - u));
    float wb = (b_5.w * u);
    float sum_4 = (wa + wb);
    if ((sum_4 == 0.0)) {
        return (0.0).xxxx;
    }
    float left_1 = (wa / sum_4);
    float right_1 = (wb / sum_4);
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
    return float4((clamp(_e89, (0.0).xxx, (1.0).xxx) * sum_4), sum_4);
}

bool is_finite(float v_7)
{
    return ((asuint(v_7) & 2147483647u) < 2139095040u);
}

float euclid(float v_8, float m_3)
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
        const bool _e15 = is_finite(v_8);
        local_38 = !(_e15);
    } else {
        local_38 = true;
    }
    bool _e18 = local_38;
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
    uint i_8 = 0u;
    bool local_41 = (bool)0;
    bool local_42 = (bool)0;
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
    float u_3 = ((t_4 - oa) / delta_1);
    const float4 _e84 = data(a_at);
    const float4 _e85 = data(b_at);
    if (!((u_3 == 0.0))) {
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
    float a_14 = clamp(c_5.w, 0.0, 1.0);
    return float4((clamp(c_5.xyz, (0.0).xxx, (1.0).xxx) * a_14), a_14);
}

uint4 gradient_color(uint at_2, float t_in, uint extend_3, uint space_1, uint count_1, float2 dt, int x_4, int y_5)
{
    bool local_43 = (bool)0;
    float4 sum = (0.0).xxxx;
    uint i_9 = 0u;
    bool local_44 = (bool)0;
    float phase = 0.0;
    bool local_45 = (bool)0;
    uint hi_4 = 0u;
    uint i_10 = 0u;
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
    float first = _e32.x;
    const float4 _e41 = data(((at_2 + ((count_1 - 1u) * 3u)) + 2u));
    float last_1 = _e41.x;
    float period = (last_1 - first);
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
                float step_2 = max((_e84.x - _e92.x), 0.0);
                if ((step_2 > 0.0)) {
                    const bool _e101 = is_finite(step_2);
                    local_44 = _e101;
                } else {
                    local_44 = false;
                }
                bool _e103 = local_44;
                if (_e103) {
                    uint _e104 = i_9;
                    const float4 _e108 = data((at_2 + (_e104 * 3u)));
                    const float4 _e109 = premul_stop(_e108);
                    uint _e110 = i_9;
                    const float4 _e116 = data((at_2 + ((_e110 + 1u) * 3u)));
                    const float4 _e117 = premul_stop(_e116);
                    float4 _e118 = sum;
                    sum = (_e118 + ((0.5 * (_e109 + _e117)) * step_2));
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
        local_45 = any((_e154 != _e160));
    } else {
        local_45 = false;
    }
    bool _e168 = local_45;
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
    bool local_50 = (bool)0;
    bool local_51 = (bool)0;
    bool local_52 = (bool)0;
    bool local_53 = (bool)0;
    bool local_54 = (bool)0;
    float near_1 = 0.0;
    float far = (float)0;
    float t_5 = (float)0;
    float2 slope = (0.0).xx;

    float dd = dot(g.xy, g.xy);
    float a_15 = (dd - (g.w * g.w));
    float size_2 = (dd + (g.w * g.w));
    float b_11 = (dot(q_1, g.xy) + (g.z * g.w));
    float c_9 = (dot(q_1, q_1) - (g.z * g.z));
    float disc = ((b_11 * b_11) - (a_15 * c_9));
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
    float s_9 = (b_11 + ((b_11 < 0.0) ? -(root) : root));
    if ((s_9 != 0.0)) {
        near_1 = (c_9 / s_9);
    }
    float _e78 = near_1;
    far = _e78;
    if ((abs(a_15) > (1e-6 * size_2))) {
        far = (s_9 / a_15);
    }
    float _e85 = near_1;
    float _e86 = far;
    t_5 = max(_e85, _e86);
    float _e90 = t_5;
    if (((g.z + (_e90 * g.w)) < 0.0)) {
        float _e96 = near_1;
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
                    local_55 = _e64;
                } else {
                    local_55 = false;
                }
                bool _e66 = local_55;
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
                        local_56 = (ry_2 > 0.0);
                    } else {
                        local_56 = false;
                    }
                    bool _e93 = local_56;
                    if (_e93) {
                        const bool _e96 = is_finite(rx_2);
                        local_57 = _e96;
                    } else {
                        local_57 = false;
                    }
                    bool _e98 = local_57;
                    if (_e98) {
                        const bool _e101 = is_finite(ry_2);
                        local_58 = _e101;
                    } else {
                        local_58 = false;
                    }
                    bool valid = local_58;
                    if (valid) {
                        float2 d_2 = (q_5 - _e21.xy);
                        if ((rx_2 == ry_2)) {
                            t_6 = (length(d_2) / rx_2);
                        } else {
                            t_6 = length((d_2 / float2(rx_2, ry_2)));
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
                            float2 u_4 = (d_2 / float2(rx_2, ry_2));
                            float _e131 = t_6;
                            float2 g_1 = ((u_4 / (_e131).xx) / float2(rx_2, ry_2));
                            dt_1 = float2(dot(g_1, _e24.xy), dot(g_1, _e24.zw));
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
            int2 pixel_2 = naga_f2i32(floor(p_10));
            float _e213 = t_6;
            float2 _e220 = dt_1;
            const uint4 _e223 = gradient_color((at_3 + 4u), _e213, naga_f2u32(_e10.y), naga_f2u32(_e10.z), naga_f2u32(_e10.w), _e220, pixel_2.x, pixel_2.y);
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

float4 fetch_source(int2 at_4, float4 rect, bool clamped, bool second)
{
    int2 i_11 = (int2)0;
    bool local_63 = (bool)0;
    bool local_64 = (bool)0;
    bool local_65 = (bool)0;

    int2 origin_1 = naga_f2i32(rect.xy);
    int2 size_3 = naga_f2i32(rect.zw);
    i_11 = asint(asuint(at_4) - asuint(origin_1));
    if (clamped) {
        int2 _e10 = i_11;
        i_11 = clamp(_e10, (int(0)).xx, asint(asuint(size_3) - asuint((int(1)).xx)));
    } else {
        int _e18 = i_11.x;
        if (!((_e18 < int(0)))) {
            int _e25 = i_11.y;
            local_63 = (_e25 < int(0));
        } else {
            local_63 = true;
        }
        bool _e29 = local_63;
        if (!(_e29)) {
            int _e34 = i_11.x;
            local_64 = (_e34 >= size_3.x);
        } else {
            local_64 = true;
        }
        bool _e38 = local_64;
        if (!(_e38)) {
            int _e43 = i_11.y;
            local_65 = (_e43 >= size_3.y);
        } else {
            local_65 = true;
        }
        bool _e47 = local_65;
        if (_e47) {
            return (0.0).xxxx;
        }
    }
    if (second) {
        int2 _e51 = i_11;
        float4 _e53 = second_tex.Load(int3(_e51, int(0)));
        return _e53;
    }
    int2 _e55 = i_11;
    float4 _e57 = source_tex.Load(int3(_e55, int(0)));
    return _e57;
}

float4 bilinear(float2 p_11, float4 rect_1, bool clamped_1, bool second_1)
{
    float2 q_6 = (p_11 - (0.5).xx);
    float2 f_2 = floor(q_6);
    float2 uv_2 = (q_6 - f_2);
    int2 i_14 = naga_f2i32(f_2);
    const float4 _e10 = fetch_source(i_14, rect_1, clamped_1, second_1);
    const float4 _e15 = fetch_source(asint(asuint(i_14) + asuint(int2(int(1), int(0)))), rect_1, clamped_1, second_1);
    const float4 _e20 = fetch_source(asint(asuint(i_14) + asuint(int2(int(0), int(1)))), rect_1, clamped_1, second_1);
    const float4 _e25 = fetch_source(asint(asuint(i_14) + asuint(int2(int(1), int(1)))), rect_1, clamped_1, second_1);
    float4 top_1 = (_e10 + ((_e15 - _e10) * uv_2.x));
    float4 bottom_2 = (_e20 + ((_e25 - _e20) * uv_2.x));
    return (top_1 + ((bottom_2 - top_1) * uv_2.y));
}

uint4 naga_div(uint4 lhs, uint4 rhs) {
    return lhs / (rhs == 0u ? 1u : rhs);
}

float4 downsample(int2 pixel, uint step_1, bool clamped_2)
{
    uint4 sum_1 = (0u).xxxx;
    int y_6 = int(0);
    int x_5 = (int)0;

    int s_10 = int(step_1);
    int2 origin_2 = asint(asuint(pixel) * asuint(s_10));
    bool loop_init_12 = true;
    [loop] while(true) {
        if (!loop_init_12) {
            int _e31 = y_6;
            y_6 = asint(asuint(_e31) + asuint(int(1)));
        }
        loop_init_12 = false;
        int _e10 = y_6;
        if ((_e10 < s_10)) {
        } else {
            break;
        }
        {
            x_5 = int(0);
            bool loop_init_13 = true;
            [loop] while(true) {
                if (!loop_init_13) {
                    int _e28 = x_5;
                    x_5 = asint(asuint(_e28) + asuint(int(1)));
                }
                loop_init_13 = false;
                int _e14 = x_5;
                if ((_e14 < s_10)) {
                } else {
                    break;
                }
                {
                    uint4 _e16 = sum_1;
                    int _e17 = x_5;
                    int _e18 = y_6;
                    float4 _e23 = params.source;
                    const float4 _e25 = fetch_source(asint(asuint(origin_2) + asuint(int2(_e17, _e18))), _e23, clamped_2, false);
                    const uint4 _e26 = bytes(_e25);
                    sum_1 = (_e16 + _e26);
                }
            }
        }
    }
    uint n_3 = (step_1 * step_1);
    uint4 _e35 = sum_1;
    const float4 _e42 = to_unorm(naga_div((_e35 + (naga_div(n_3, 2u)).xxxx), (n_3).xxxx));
    return _e42;
}

float4 blur(int2 pixel_1, bool clamped_3)
{
    float4 sum_2 = (float4)0;
    uint k_6 = 1u;

    float4 _e4 = params.args;
    int2 axis = naga_f2i32(_e4.xy);
    float4 _e9 = params.source;
    const float4 _e11 = fetch_source(pixel_1, _e9, clamped_3, false);
    sum_2 = _e11;
    uint radius_1 = params.ids.w;
    bool loop_init_14 = true;
    [loop] while(true) {
        if (!loop_init_14) {
            uint _e39 = k_6;
            k_6 = (_e39 + 1u);
        }
        loop_init_14 = false;
        uint _e19 = k_6;
        if ((_e19 <= radius_1)) {
        } else {
            break;
        }
        {
            uint _e21 = k_6;
            int2 offset = asint(asuint(axis) * asuint(int(_e21)));
            float4 _e27 = params.source;
            const float4 _e29 = fetch_source(asint(asuint(pixel_1) - asuint(offset)), _e27, clamped_3, false);
            float4 _e33 = params.source;
            const float4 _e35 = fetch_source(asint(asuint(pixel_1) + asuint(offset)), _e33, clamped_3, false);
            float4 _e36 = sum_2;
            sum_2 = ((_e36 + _e29) + _e35);
        }
    }
    int2 edge_8 = asint(asuint(axis) * asuint(int((radius_1 + 1u))));
    float4 _e49 = params.source;
    const float4 _e51 = fetch_source(asint(asuint(pixel_1) - asuint(edge_8)), _e49, clamped_3, false);
    float4 _e55 = params.source;
    const float4 _e57 = fetch_source(asint(asuint(pixel_1) + asuint(edge_8)), _e55, clamped_3, false);
    float4 _e58 = sum_2;
    float _e62 = params.args.z;
    float _e68 = params.args.w;
    return ((_e58 * _e62) + ((_e51 + _e57) * _e68));
}

float4 color_matrices(float4 c_6)
{
    float4 v_9 = (float4)0;
    uint m_4 = 0u;

    const uint4 _e1 = bytes(c_6);
    v_9 = float4(_e1);
    bool loop_init_15 = true;
    [loop] while(true) {
        if (!loop_init_15) {
            uint _e55 = m_4;
            m_4 = (_e55 + 1u);
        }
        loop_init_15 = false;
        uint _e6 = m_4;
        uint _e10 = params.ids.w;
        if ((_e6 < _e10)) {
        } else {
            break;
        }
        {
            uint _e12 = m_4;
            uint at_9 = (_e12 * 3u);
            float a_16 = v_9.w;
            float4 _e20 = params.weights[at_9];
            float4 _e21 = v_9;
            float r_6 = floor((clamp(dot(_e20, _e21), 0.0, a_16) + 0.5));
            float4 _e33 = params.weights[(at_9 + 1u)];
            float4 _e34 = v_9;
            float g_3 = floor((clamp(dot(_e33, _e34), 0.0, a_16) + 0.5));
            float4 _e46 = params.weights[(at_9 + 2u)];
            float4 _e47 = v_9;
            float b_12 = floor((clamp(dot(_e46, _e47), 0.0, a_16) + 0.5));
            v_9 = float4(r_6, g_3, b_12, a_16);
        }
    }
    float4 _e58 = v_9;
    return (_e58 / (255.0).xxxx);
}

float4 free_matrix(float4 c_7)
{
    float4 v_10 = (0.0).xxxx;

    const uint4 _e1 = bytes(c_7);
    float4 p_13 = float4(_e1);
    if ((p_13.w > 0.0)) {
        v_10 = float4((p_13.xyz / (p_13.w).xxx), (p_13.w / 255.0));
    }
    float4 _e20 = params.weights[0];
    float4 _e24 = params.weights[1];
    float4 _e28 = params.weights[2];
    float4 _e32 = params.weights[3];
    float4x4 m_6 = float4x4(_e20, _e24, _e28, _e32);
    float4 _e34 = v_10;
    float4 _e38 = params.color;
    float4 mixed = clamp((mul(m_6, _e34) + _e38), (0.0).xxxx, (1.0).xxxx);
    float alpha = (mixed.w * 255.0);
    return (floor((float4((mixed.xyz * alpha), alpha) + (0.5).xxxx)) / (255.0).xxxx);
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
    float4 near = (float4)0;
    uint4 shadow = (uint4)0;

    float2 _e4 = globals.origin;
    float2 device_1 = (position.xy + _e4);
    int2 pixel_3 = naga_f2i32(floor(device_1));
    uint _e11 = params.ids.y;
    bool clamped_4 = (_e11 != 0u);
    uint _e17 = params.ids.x;
    switch(_e17) {
        case 1u: {
            uint _e21 = params.ids.z;
            const float4 _e22 = downsample(pixel_3, _e21, clamped_4);
            return _e22;
        }
        case 2u: {
            const float4 _e23 = blur(pixel_3, clamped_4);
            const uint4 _e24 = bytes(_e23);
            const float4 _e25 = to_unorm(_e24);
            return _e25;
        }
        case 3u: {
            uint _e29 = params.ids.z;
            float step_3 = float(_e29);
            uint _e35 = params.ids.z;
            if ((_e35 == 1u)) {
                float4 _e40 = params.source;
                const float4 _e42 = fetch_source(pixel_3, _e40, clamped_4, false);
                near = _e42;
            } else {
                float4 _e47 = params.source;
                const float4 _e49 = bilinear((device_1 / (step_3).xx), _e47, clamped_4, false);
                const uint4 _e50 = bytes(_e49);
                const float4 _e51 = to_unorm(_e50);
                near = _e51;
            }
            float _e55 = params.args.x;
            if ((_e55 == 0.0)) {
                float4 _e58 = near;
                return _e58;
            }
            float _e62 = params.args.y;
            float4 _e67 = params.second;
            const float4 _e69 = bilinear((device_1 / (_e62).xx), _e67, clamped_4, true);
            float4 _e70 = near;
            float4 _e71 = near;
            float _e76 = params.args.x;
            const uint4 _e79 = pack_premul((_e70 + ((_e69 - _e71) * _e76)));
            const float4 _e80 = to_unorm(_e79);
            return _e80;
        }
        case 4u: {
            float4 _e83 = params.source;
            const float4 _e85 = fetch_source(pixel_3, _e83, clamped_4, false);
            const float4 _e86 = color_matrices(_e85);
            return _e86;
        }
        case 5u: {
            float4 _e89 = params.source;
            const float4 _e91 = fetch_source(pixel_3, _e89, clamped_4, false);
            return float4(0.0, 0.0, 0.0, _e91.w);
        }
        case 6u: {
            float4 _e99 = params.source;
            const float4 _e102 = fetch_source(pixel_3, _e99, false, false);
            const uint4 _e103 = bytes(_e102);
            float _e108 = params.args.z;
            if ((_e108 != 0.0)) {
                float4 _e113 = params.args;
                float4 _e119 = params.second;
                const float4 _e122 = fetch_source(asint(asuint(pixel_3) - asuint(naga_f2i32(_e113.xy))), _e119, false, true);
                const uint4 _e123 = bytes(_e122);
                shadow = _e123;
            } else {
                float4 _e126 = params.args;
                float4 _e131 = params.second;
                const float4 _e134 = bilinear((device_1 - _e126.xy), _e131, false, true);
                const uint4 _e135 = pack_premul(_e134);
                shadow = _e135;
            }
            float4 _e138 = params.color;
            const uint4 _e139 = bytes(_e138);
            uint _e141 = shadow.w;
            const uint4 _e142 = scale_px(_e139, _e141);
            const uint4 _e146 = scale_px(_e142, (255u - _e103.w));
            const float4 _e148 = to_unorm((_e103 + _e146));
            return _e148;
        }
        case 7u: {
            float4 _e151 = params.source;
            const float4 _e153 = fetch_source(pixel_3, _e151, clamped_4, false);
            const float4 _e154 = free_matrix(_e153);
            return _e154;
        }
        default: {
            float4 _e157 = params.source;
            const float4 _e159 = fetch_source(pixel_3, _e157, clamped_4, false);
            return _e159;
        }
    }
}
