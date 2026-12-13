#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#include <sys/attr.h>
#include <unistd.h>

int set_movie_birthtime(int fd, int64_t seconds) {
    struct attrlist attrs = {
        .bitmapcount = ATTR_BIT_MAP_COUNT,
        .commonattr = ATTR_CMN_CRTIME,
    };
    struct timespec date = { .tv_sec = seconds };
    return fsetattrlist(fd, &attrs, &date, sizeof(date), 0);
}

static CGImageSourceRef source(const char *path) {
    NSURL *url = [NSURL fileURLWithPath:@(path)];
    return CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
}

// Return only the selected fields. The caller owns the UTF-8 string.
char *photo_info(const char *path) {
    @autoreleasepool {
        CGImageSourceRef src = source(path);
        if (!src) return NULL;
        NSDictionary *p = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
        CFRelease(src);
        NSNumber *w = p[@"PixelWidth"], *h = p[@"PixelHeight"];
        if (!w || !h) return NULL;
        BOOL rotate = [p[@"Orientation"] intValue] >= 5;
        NSDictionary *exif = p[@"{Exif}"], *tiff = p[@"{TIFF}"], *gps = p[@"{GPS}"];
        NSMutableDictionary *info = [@{@"width": rotate ? h : w, @"height": rotate ? w : h} mutableCopy];
        info[@"make"] = tiff[@"Make"];
        info[@"model"] = tiff[@"Model"];
        info[@"date"] = exif[@"DateTimeOriginal"];
        info[@"offset"] = exif[@"OffsetTimeOriginal"];
        if (gps[@"Latitude"] && gps[@"Longitude"] && gps[@"LatitudeRef"] && gps[@"LongitudeRef"]) {
            double lat = [gps[@"Latitude"] doubleValue], lon = [gps[@"Longitude"] doubleValue];
            if ([gps[@"LatitudeRef"] isEqual:@"S"]) lat = -lat;
            if ([gps[@"LongitudeRef"] isEqual:@"W"]) lon = -lon;
            info[@"location"] = [NSString stringWithFormat:@"%+09.6f%+010.6f/", lat, lon];
        }
        NSData *data = [NSJSONSerialization dataWithJSONObject:info options:0 error:nil];
        return data ? strndup(data.bytes, data.length) : NULL;
    }
}

void free_info(char *info) { free(info); }

// ImageIO applies all eight EXIF orientations before drawing into Rust's buffer.
bool render_photo(const char *path, size_t w, size_t h, unsigned char *pixels) {
    @autoreleasepool {
        CGImageSourceRef src = source(path);
        if (!src) return false;
        NSDictionary *options = @{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(MAX(w, h))
        };
        CGImageRef image = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)options);
        CFRelease(src);
        if (!image) return false;
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(pixels, w, h, 8, w * 4, rgb,
            kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst);
        CGColorSpaceRelease(rgb);
        if (ctx) {
            CGRect rect = CGRectMake(0, 0, w, h);
            CGContextSetRGBFillColor(ctx, 0, 0, 0, 1);
            CGContextFillRect(ctx, rect);
            CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
            CGContextDrawImage(ctx, rect, image);
            CGContextRelease(ctx);
        }
        CGImageRelease(image);
        return ctx != NULL;
    }
}
