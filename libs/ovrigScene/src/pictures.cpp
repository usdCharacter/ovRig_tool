// Pictures of materials, through OpenUSD's own readers -- see materials.h.
#include "materials.h"

#include "pxr/base/gf/half.h"
#include "pxr/imaging/hio/image.h"
#include "pxr/imaging/hio/types.h"

#include <algorithm>
#include <cmath>

namespace ovrig {
namespace {

// A linear number as sRGB holds it in a byte.
uint8_t
Encoded(float v)
{
    v = std::isfinite(v) ? std::clamp(v, 0.0f, 1.0f) : 0.0f;
    v = v <= 0.0031308f ? v * 12.92f
                        : 1.055f * std::pow(v, 1.0f / 2.4f) - 0.055f;
    return uint8_t(v * 255.0f + 0.5f);
}

uint8_t
Plain(float v)
{
    v = std::isfinite(v) ? std::clamp(v, 0.0f, 1.0f) : 0.0f;
    return uint8_t(v * 255.0f + 0.5f);
}

} // namespace

bool
ReadPicture(const std::string &file, uint32_t space, uint32_t most, Picture *out)
{
    const HioImage::SourceColorSpace as = space == 1   ? HioImage::Raw
                                          : space == 2 ? HioImage::SRGB
                                                       : HioImage::Auto;
    const HioImageSharedPtr image = HioImage::OpenForReading(
        file, /*subimage=*/0, /*mip=*/0, as, /*suppressErrors=*/true);
    if (!image || image->GetWidth() <= 0 || image->GetHeight() <= 0 || !most) {
        return false;
    }
    const HioFormat format = image->GetFormat();
    const HioType type = HioGetHioType(format);
    const int parts = HioGetComponentCount(format);
    const bool bytes = type == HioTypeUnsignedByte ||
                       type == HioTypeUnsignedByteSRGB;
    if (HioIsCompressed(format) || parts < 1 || parts > 4 ||
        !(bytes || type == HioTypeFloat || type == HioTypeHalfFloat ||
          type == HioTypeUnsignedShort)) {
        return false;
    }
    // The reader makes only bytes smaller as it should; the rest come whole
    // and are the caller's to halve.
    const double shrink =
        bytes ? std::min(1.0, double(most) / std::max(image->GetWidth(),
                                                      image->GetHeight()))
              : 1.0;
    HioImage::StorageSpec to;
    to.width = std::max(1, int(image->GetWidth() * shrink));
    to.height = std::max(1, int(image->GetHeight() * shrink));
    to.depth = 1;
    to.format = format;
    const size_t count = size_t(to.width) * size_t(to.height);
    std::vector<uint8_t> raw(count * HioGetDataSizeOfFormat(format));
    to.data = raw.data();
    if (!image->Read(to)) {
        return false;
    }
    out->width = uint32_t(to.width);
    out->height = uint32_t(to.height);
    // More than a byte a part is linear, and is kept as sRGB to lose least
    // in the dark, but for numbers that are no colour.
    out->srgb = bytes ? image->IsColorSpaceSRGB() : space != 1;
    out->texels.resize(count * 4);
    const auto part = [&](size_t at) -> float {
        switch (type) {
        case HioTypeFloat:
            return reinterpret_cast<const float *>(raw.data())[at];
        case HioTypeHalfFloat:
            return float(reinterpret_cast<const GfHalf *>(raw.data())[at]);
        default:
            return float(reinterpret_cast<const uint16_t *>(raw.data())[at]) /
                   65535.0f;
        }
    };
    for (size_t i = 0; i < count; ++i) {
        uint8_t *const texel = &out->texels[i * 4];
        for (int k = 0; k < 4; ++k) {
            // One part is grey, and so are the first of two.
            const bool opacity = k == 3;
            const int of = opacity ? (parts == 2 ? 1 : 3)
                                   : (parts < 3 ? 0 : k);
            if (of >= parts) {
                texel[k] = 255;
                continue;
            }
            const size_t at = i * size_t(parts) + size_t(of);
            texel[k] = bytes ? raw[at]
                       : opacity || !out->srgb ? Plain(part(at))
                                               : Encoded(part(at));
        }
    }
    return true;
}

} // namespace ovrig
