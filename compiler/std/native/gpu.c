/* The Vulkan backend of `ui.gpu` (compiler/std/ui/gpu.uni; docs/std/ui.md, "The GPU
 * renderer"): the C side, which makes the Vulkan objects and runs a frame that the Uni side
 * has already batched into instance data, clips and a list of operations.
 *
 * Vulkan is loaded with dlopen when a device is first opened, not linked, so a program that
 * imports `ui` builds and runs on a machine without Vulkan (macOS, a container without a
 * driver), and only `gpu.open()` fails there. The headers are the Khronos ones vendored in
 * compiler/third_party/vulkan, so nothing needs to be installed to build either.
 *
 * Drawing is Vulkan 1.0 with no extension, so lavapipe (Mesa's software Vulkan, which the
 * tests use), desktop drivers, Android and MoltenVK all run it. One device, one queue: a frame
 * drawn offscreen is recorded, submitted and waited for, as a headless renderer and its tests
 * want; the process keeps one instance once it has one. A device also presents in windows
 * of X11, Wayland and Android, through the extensions of a surface and a swapchain where the
 * loader and driver have them ("Presenting in a window", below): there two frames are in
 * flight, each with a command buffer of its own. */

#define VK_NO_PROTOTYPES
#include <vulkan/vulkan_core.h>

#include <dlfcn.h>
#if defined(__GLIBC__)
#include <malloc.h>
#endif
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "gpu_shaders.h"

/* Whether a device presents in windows here: X11's and Wayland's on Linux and the BSDs, and
 * Android's. */
#if !defined(__APPLE__)
#define UNI_GPU_WINDOWS 1
#else
#define UNI_GPU_WINDOWS 0
#endif
#if defined(__APPLE__)
#include <TargetConditionals.h>

/* The shaders' Metal Shading Language, which a program compiles when it holds no Metal library;
 * a release build that holds one leaves it out (compiler/src/metallib.rs). */
#if !defined(UNI_GPU_NO_MSL)
#include "gpu_msl.h"
#endif
#endif

#define FUNCTIONS(X)                                                                               \
    X(vkEnumeratePhysicalDevices)                                                                  \
    X(vkGetPhysicalDeviceProperties)                                                               \
    X(vkGetPhysicalDeviceQueueFamilyProperties)                                                    \
    X(vkGetPhysicalDeviceMemoryProperties)                                                         \
    X(vkEnumerateDeviceExtensionProperties)                                                        \
    X(vkCreateDevice)                                                                              \
    X(vkGetDeviceProcAddr)                                                                         \
    X(vkDestroyDevice)                                                                             \
    X(vkGetDeviceQueue)                                                                            \
    X(vkDeviceWaitIdle)                                                                            \
    X(vkCreateCommandPool)                                                                         \
    X(vkDestroyCommandPool)                                                                        \
    X(vkAllocateCommandBuffers)                                                                    \
    X(vkBeginCommandBuffer)                                                                        \
    X(vkEndCommandBuffer)                                                                          \
    X(vkResetCommandBuffer)                                                                        \
    X(vkQueueSubmit)                                                                               \
    X(vkCreateFence)                                                                               \
    X(vkDestroyFence)                                                                              \
    X(vkWaitForFences)                                                                             \
    X(vkResetFences)                                                                               \
    X(vkCreateImage)                                                                               \
    X(vkDestroyImage)                                                                              \
    X(vkGetImageMemoryRequirements)                                                                \
    X(vkAllocateMemory)                                                                            \
    X(vkFreeMemory)                                                                                \
    X(vkBindImageMemory)                                                                           \
    X(vkCreateImageView)                                                                           \
    X(vkDestroyImageView)                                                                          \
    X(vkCreateBuffer)                                                                              \
    X(vkDestroyBuffer)                                                                             \
    X(vkGetBufferMemoryRequirements)                                                               \
    X(vkBindBufferMemory)                                                                          \
    X(vkMapMemory)                                                                                 \
    X(vkUnmapMemory)                                                                               \
    X(vkCreateRenderPass)                                                                          \
    X(vkDestroyRenderPass)                                                                         \
    X(vkCreateFramebuffer)                                                                         \
    X(vkDestroyFramebuffer)                                                                        \
    X(vkCreateShaderModule)                                                                        \
    X(vkDestroyShaderModule)                                                                       \
    X(vkCreatePipelineLayout)                                                                      \
    X(vkDestroyPipelineLayout)                                                                     \
    X(vkCreateGraphicsPipelines)                                                                   \
    X(vkDestroyPipeline)                                                                           \
    X(vkCreateDescriptorSetLayout)                                                                 \
    X(vkDestroyDescriptorSetLayout)                                                                \
    X(vkCreateDescriptorPool)                                                                      \
    X(vkDestroyDescriptorPool)                                                                     \
    X(vkResetDescriptorPool)                                                                       \
    X(vkAllocateDescriptorSets)                                                                    \
    X(vkUpdateDescriptorSets)                                                                      \
    X(vkCreateSampler)                                                                             \
    X(vkDestroySampler)                                                                            \
    X(vkCmdPipelineBarrier)                                                                        \
    X(vkCmdBeginRenderPass)                                                                        \
    X(vkCmdEndRenderPass)                                                                          \
    X(vkCmdBindPipeline)                                                                           \
    X(vkCmdBindVertexBuffers)                                                                      \
    X(vkCmdBindDescriptorSets)                                                                     \
    X(vkCmdPushConstants)                                                                          \
    X(vkCmdDraw)                                                                                   \
    X(vkCmdSetViewport)                                                                            \
    X(vkCmdSetScissor)                                                                             \
    X(vkCmdCopyBufferToImage)                                                                      \
    X(vkCmdCopyImageToBuffer)                                                                      \
    X(vkCmdBlitImage)                                                                              \
    X(vkCmdClearColorImage)                                                                        \
    X(vkCreateSemaphore)                                                                           \
    X(vkDestroySemaphore)

/* Presenting in a window: functions of extensions, which the loader may not have. */
#define WSI_FUNCTIONS(X)                                                                           \
    X(vkDestroySurfaceKHR)                                                                         \
    X(vkGetPhysicalDeviceSurfaceSupportKHR)                                                        \
    X(vkGetPhysicalDeviceSurfaceCapabilitiesKHR)                                                   \
    X(vkGetPhysicalDeviceSurfaceFormatsKHR)                                                        \
    X(vkGetPhysicalDeviceSurfacePresentModesKHR)                                                   \
    X(vkCreateSwapchainKHR)                                                                        \
    X(vkDestroySwapchainKHR)                                                                       \
    X(vkGetSwapchainImagesKHR)                                                                     \
    X(vkAcquireNextImageKHR)                                                                       \
    X(vkQueuePresentKHR)

/* The pipelines, in the order of the Uni side's numbers. */
enum { P_QUAD, P_SHADOW, P_UNDERLINE, P_MONO, P_POLY, P_PATH, P_GRADIENT, P_COPY, P_BLUR, P_LAYER, P_BACKDROP, P_COUNT };

/* The operations of a frame, as the Uni side writes them: words of a list of `int32_t`. */
enum {
    OP_BEGIN = 1,    /* surface, load (0 clears to the colour at params[3rd word]), param */
    OP_END = 2,      /* */
    OP_DRAW = 3,     /* pipeline, first float of the instances (or vertices), count */
    OP_BLUR = 4,     /* surface, param: the rectangle x, y, width, height and the deviation */
    OP_BACKDROP = 5, /* param: rectangle, radii, tint, saturation, clip */
    OP_LAYER = 6,    /* surface, param: rectangle, opacity, clip */
    OP_TEXTURE = 7,  /* texture, first float of the polychrome instances, count */
};

#define MAX_LAYERS 8
/* Textures of their own a frame can draw from (`uni_gpu_texture`), such as a video's frames. */
#define MAX_TEXTURES 64
#define MAX_SETS 128 /* of the pool's 256: every texture, and the layers' and blurs' surfaces */
#define PUSH_FLOATS 24

typedef struct {
    VkImage image;
    VkDeviceMemory memory;
    VkImageView view;
    VkFramebuffer framebuffer;
    int32_t w, h;
    VkImageLayout layout;
} Tex;

typedef struct {
    VkBuffer buffer;
    VkDeviceMemory memory;
    void *map;
    VkDeviceSize size;
} Buf;

/* What a frame being recorded, or in flight, uses alone: its command buffer and the fence
 * that says it is done, its descriptor sets, the buffers its instances and clips are copied
 * into, and the semaphore that says the image it presents in is free. */
typedef struct {
    VkCommandBuffer cmd;
    VkFence fence;
    int busy; /* submitted, and its fence not waited for since */
    VkDescriptorPool descriptors;
    Buf instances, clips;
    VkSemaphore acquired;
} Slot;

/* Frames presented in a window that may be in flight at once: the next one is batched and
 * recorded while the last one is drawn. */
#define FRAMES 2

typedef struct uni_gpu {
    PFN_vkGetInstanceProcAddr vkGetInstanceProcAddr;
#define DECLARE(name) PFN_##name name;
    FUNCTIONS(DECLARE)
    WSI_FUNCTIONS(DECLARE)
#undef DECLARE
    VkInstance instance;
    VkPhysicalDevice physical;
    VkDevice device;
    VkQueue queue;
    uint32_t family;
    VkPhysicalDeviceMemoryProperties memory;
    char name[VK_MAX_PHYSICAL_DEVICE_NAME_SIZE];
    int32_t software;
    VkCommandPool pool;
    /* The slots of the frames, and the one being recorded: the first for everything that
     * waits for its work (uploads, offscreen frames, read-backs), each in turn for frames
     * presented in a window. */
    Slot slots[FRAMES];
    Slot *cur;
    int32_t next_slot;
    /* Whether the device presents in windows (VK_KHR_swapchain). */
    int32_t swapchain;
    /* The queue is used by one thread at a time: this one, and the thread that presents
     * frames in windows, which may wait there until a frame is drawn (Mesa's software
     * presenting does: it copies the frame out). It presents the surface given, then clears
     * it; `present_lock` guards these. */
    pthread_mutex_t queue_lock;
    pthread_mutex_t present_lock;
    pthread_cond_t present_cond;
    pthread_t present_thread;
    int32_t present_started, present_quit;
    struct uni_gpu_surface *present_surface;
    uint32_t present_image;
    VkRenderPass pass_clear, pass_load;
    VkDescriptorSetLayout set_layout;
    VkPipelineLayout layout;
    VkPipeline pipelines[P_COUNT];
    VkSampler sampler;
    Tex atlas[2];
    Tex dummy;
    Tex textures[MAX_TEXTURES];
    Buf staging, readback;
    /* The target whose pixels `readback` holds, as its last frame left them, or null. */
    struct uni_gpu_target *read_target;
    char error[512];
} G;

typedef struct uni_gpu_target {
    int32_t w, h;
    Tex color;
    Tex layers[MAX_LAYERS];
    Tex blur[2];
    /* The last blur: which texture holds it, where on the surface it starts, how many times
     * smaller it is, and its size. */
    int32_t blur_result;
    float blur_x, blur_y, blur_factor, blur_w, blur_h;
} T;

static const VkFormat COLOR = VK_FORMAT_R8G8B8A8_UNORM;

static int fail(G *g, const char *what, VkResult r) {
    snprintf(g->error, sizeof g->error, "%s failed (VkResult %d)", what, (int)r);
    return -1;
}

#define CHECK(call, what)                                                                          \
    do {                                                                                           \
        VkResult r_ = (call);                                                                      \
        if (r_ != VK_SUCCESS) return fail(g, what, r_);                                            \
    } while (0)

/* ---- Memory */

static int memory_type(G *g, uint32_t bits, VkMemoryPropertyFlags want) {
    for (uint32_t i = 0; i < g->memory.memoryTypeCount; i++) {
        if ((bits & (1u << i)) && (g->memory.memoryTypes[i].propertyFlags & want) == want) return (int)i;
    }
    return -1;
}

static void buf_free(G *g, Buf *b) {
    if (b->buffer) {
        g->vkDestroyBuffer(g->device, b->buffer, NULL);
        g->vkFreeMemory(g->device, b->memory, NULL);
    }
    memset(b, 0, sizeof *b);
}

/* A host-visible, coherent buffer of at least `need` bytes, mapped; grown by making it again. */
static int buf_reserve(G *g, Buf *b, VkDeviceSize need, VkBufferUsageFlags usage) {
    if (need == 0) need = 256;
    if (b->buffer && b->size >= need) return 0;
    VkDeviceSize size = b->size ? b->size : 4096;
    while (size < need) size *= 2;
    buf_free(g, b);
    VkBufferCreateInfo info = {.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = size, .usage = usage, .sharingMode = VK_SHARING_MODE_EXCLUSIVE};
    CHECK(g->vkCreateBuffer(g->device, &info, NULL, &b->buffer), "vkCreateBuffer");
    VkMemoryRequirements req;
    g->vkGetBufferMemoryRequirements(g->device, b->buffer, &req);
    int type = memory_type(g, req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (type < 0) {
        snprintf(g->error, sizeof g->error, "the device has no memory the processor can see");
        return -1;
    }
    VkMemoryAllocateInfo alloc = {.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, .allocationSize = req.size, .memoryTypeIndex = (uint32_t)type};
    CHECK(g->vkAllocateMemory(g->device, &alloc, NULL, &b->memory), "vkAllocateMemory");
    CHECK(g->vkBindBufferMemory(g->device, b->buffer, b->memory, 0), "vkBindBufferMemory");
    CHECK(g->vkMapMemory(g->device, b->memory, 0, VK_WHOLE_SIZE, 0, &b->map), "vkMapMemory");
    b->size = size;
    return 0;
}

static void tex_free(G *g, Tex *t) {
    if (t->framebuffer) g->vkDestroyFramebuffer(g->device, t->framebuffer, NULL);
    if (t->view) g->vkDestroyImageView(g->device, t->view, NULL);
    if (t->image) g->vkDestroyImage(g->device, t->image, NULL);
    if (t->memory) g->vkFreeMemory(g->device, t->memory, NULL);
    memset(t, 0, sizeof *t);
}

/* A texture in device memory; `target` makes it a surface to draw on, read and copy. */
static int tex_make(G *g, Tex *t, int32_t w, int32_t h, VkFormat format, int target) {
    tex_free(g, t);
    VkImageCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
        .imageType = VK_IMAGE_TYPE_2D,
        .format = format,
        .extent = {(uint32_t)w, (uint32_t)h, 1},
        .mipLevels = 1,
        .arrayLayers = 1,
        .samples = VK_SAMPLE_COUNT_1_BIT,
        .tiling = VK_IMAGE_TILING_OPTIMAL,
        .usage = VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | (target ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT : 0),
        .sharingMode = VK_SHARING_MODE_EXCLUSIVE,
        .initialLayout = VK_IMAGE_LAYOUT_UNDEFINED,
    };
    CHECK(g->vkCreateImage(g->device, &info, NULL, &t->image), "vkCreateImage");
    VkMemoryRequirements req;
    g->vkGetImageMemoryRequirements(g->device, t->image, &req);
    int type = memory_type(g, req.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (type < 0) type = memory_type(g, req.memoryTypeBits, 0);
    VkMemoryAllocateInfo alloc = {.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, .allocationSize = req.size, .memoryTypeIndex = (uint32_t)type};
    CHECK(g->vkAllocateMemory(g->device, &alloc, NULL, &t->memory), "vkAllocateMemory");
    CHECK(g->vkBindImageMemory(g->device, t->image, t->memory, 0), "vkBindImageMemory");
    VkImageViewCreateInfo view = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
        .image = t->image,
        .viewType = VK_IMAGE_VIEW_TYPE_2D,
        .format = format,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
    CHECK(g->vkCreateImageView(g->device, &view, NULL, &t->view), "vkCreateImageView");
    if (target) {
        VkFramebufferCreateInfo fb = {
            .sType = VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO,
            .renderPass = g->pass_load,
            .attachmentCount = 1,
            .pAttachments = &t->view,
            .width = (uint32_t)w,
            .height = (uint32_t)h,
            .layers = 1,
        };
        CHECK(g->vkCreateFramebuffer(g->device, &fb, NULL, &t->framebuffer), "vkCreateFramebuffer");
    }
    t->w = w;
    t->h = h;
    t->layout = VK_IMAGE_LAYOUT_UNDEFINED;
    return 0;
}

/* Moves a texture to a layout, after everything before it and before everything after it:
 * coarse, and enough for a renderer that waits for each frame. */
static void transition(G *g, VkCommandBuffer cmd, Tex *t, VkImageLayout to) {
    VkImageMemoryBarrier b = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT,
        .dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT,
        .oldLayout = t->layout,
        .newLayout = to,
        .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .image = t->image,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
    g->vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, NULL, 0, NULL, 1, &b);
    t->layout = to;
}

/* ---- Command buffers */

static int begin(G *g) {
    CHECK(g->vkResetCommandBuffer(g->cur->cmd, 0), "vkResetCommandBuffer");
    VkCommandBufferBeginInfo info = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO, .flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT};
    CHECK(g->vkBeginCommandBuffer(g->cur->cmd, &info), "vkBeginCommandBuffer");
    return 0;
}

/* Waits until slot `i`'s last frame is done. */
static int wait_slot(G *g, int i) {
    Slot *s = &g->slots[i];
    if (!s->busy) return 0;
    s->busy = 0;
    CHECK(g->vkWaitForFences(g->device, 1, &s->fence, VK_TRUE, UINT64_MAX), "vkWaitForFences");
    return 0;
}

/* Waits for the frames in flight, and makes the first slot the one recorded: for the work that
 * waits for itself, which may change what they read. */
static int settle(G *g) {
    for (int i = 0; i < FRAMES; i++) {
        if (wait_slot(g, i)) return -1;
    }
    g->cur = &g->slots[0];
    return 0;
}

/* Waits until the frame given to the thread that presents is presented. */
static void present_drain(G *g) {
    pthread_mutex_lock(&g->present_lock);
    while (g->present_surface) pthread_cond_wait(&g->present_cond, &g->present_lock);
    pthread_mutex_unlock(&g->present_lock);
}

/* Waits until the device has done everything it was given, presenting included. */
static void idle(G *g) {
    present_drain(g);
    pthread_mutex_lock(&g->queue_lock);
    g->vkDeviceWaitIdle(g->device);
    pthread_mutex_unlock(&g->queue_lock);
    for (int i = 0; i < FRAMES; i++) g->slots[i].busy = 0;
}

/* Submits the slot's commands, waiting for `wait` (at the transfers) and signalling `signal`
 * when they are given; `async` leaves the frame in flight, and the others wait for it. */
static int submit_with(G *g, VkSemaphore wait, VkSemaphore signal, int async) {
    CHECK(g->vkEndCommandBuffer(g->cur->cmd), "vkEndCommandBuffer");
    CHECK(g->vkResetFences(g->device, 1, &g->cur->fence), "vkResetFences");
    VkPipelineStageFlags stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    VkSubmitInfo info = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
        .waitSemaphoreCount = wait ? 1 : 0,
        .pWaitSemaphores = &wait,
        .pWaitDstStageMask = &stage,
        .commandBufferCount = 1,
        .pCommandBuffers = &g->cur->cmd,
        .signalSemaphoreCount = signal ? 1 : 0,
        .pSignalSemaphores = &signal,
    };
    pthread_mutex_lock(&g->queue_lock);
    VkResult r = g->vkQueueSubmit(g->queue, 1, &info, g->cur->fence);
    pthread_mutex_unlock(&g->queue_lock);
    if (r != VK_SUCCESS) return fail(g, "vkQueueSubmit", r);
    g->cur->busy = 1;
    if (async) return 0;
    return wait_slot(g, (int)(g->cur - g->slots));
}

static int submit(G *g) {
    return submit_with(g, VK_NULL_HANDLE, VK_NULL_HANDLE, 0);
}

/* ---- Opening a device */

static void *load_library(void) {
    const char *forced = getenv("UNI_VULKAN_LIBRARY");
    if (forced && *forced) return dlopen(forced, RTLD_NOW | RTLD_LOCAL);
#if defined(__APPLE__) && TARGET_OS_IPHONE
    /* iOS loads no library by name: it draws with Metal (compiler/std/ui/metal.uni). */
    static const char *names[] = {NULL};
#elif defined(__APPLE__)
    static const char *names[] = {"libvulkan.1.dylib", "libvulkan.dylib", "libMoltenVK.dylib", NULL};
#elif defined(__ANDROID__)
    static const char *names[] = {"libvulkan.so", NULL};
#else
    static const char *names[] = {"libvulkan.so.1", "libvulkan.so", NULL};
#endif
    for (int i = 0; names[i]; i++) {
        void *h = dlopen(names[i], RTLD_NOW | RTLD_LOCAL);
        if (h) return h;
    }
    return NULL;
}

static int has_extension(const VkExtensionProperties *list, uint32_t n, const char *name) {
    for (uint32_t i = 0; i < n; i++) {
        if (strcmp(list[i].extensionName, name) == 0) return 1;
    }
    return 0;
}

/* The window systems a device can present in, as `uni_gpu_surface` numbers them, and the
 * instance extension of each. */
enum { WS_XLIB, WS_XCB, WS_WAYLAND, WS_ANDROID, WS_COUNT };
#if UNI_GPU_WINDOWS
static const char *const WS_EXTENSIONS[WS_COUNT] = {"VK_KHR_xlib_surface", "VK_KHR_xcb_surface", "VK_KHR_wayland_surface", "VK_KHR_android_surface"};
#endif

/* Which of them the instance has, a bit for each, when it has VK_KHR_surface. */
static int32_t instance_systems;

/* Makes the instance, into `out`. */
static int create_instance(G *g, VkInstance *out) {
    PFN_vkCreateInstance create = (PFN_vkCreateInstance)g->vkGetInstanceProcAddr(NULL, "vkCreateInstance");
    PFN_vkEnumerateInstanceExtensionProperties enumerate = (PFN_vkEnumerateInstanceExtensionProperties)g->vkGetInstanceProcAddr(NULL, "vkEnumerateInstanceExtensionProperties");
    PFN_vkEnumerateInstanceLayerProperties layers = (PFN_vkEnumerateInstanceLayerProperties)g->vkGetInstanceProcAddr(NULL, "vkEnumerateInstanceLayerProperties");
    if (!create || !enumerate) {
        snprintf(g->error, sizeof g->error, "the Vulkan loader has no vkCreateInstance");
        return -1;
    }
    uint32_t n = 0;
    enumerate(NULL, &n, NULL);
    VkExtensionProperties *exts = calloc(n ? n : 1, sizeof *exts);
    enumerate(NULL, &n, exts);
    const char *enabled[2 + WS_COUNT];
    uint32_t count = 0;
    VkInstanceCreateFlags flags = 0;
    /* MoltenVK and other drivers that are not quite conformant are listed only on request. */
    if (has_extension(exts, n, "VK_KHR_portability_enumeration")) {
        enabled[count++] = "VK_KHR_portability_enumeration";
        flags |= 0x00000001; /* VK_INSTANCE_CREATE_ENUMERATE_PORTABILITY_BIT_KHR */
    }
#if UNI_GPU_WINDOWS
    /* The window systems the loader has: a device presents in their windows
     * (`uni_gpu_surface`). */
    if (has_extension(exts, n, "VK_KHR_surface")) {
        enabled[count++] = "VK_KHR_surface";
        for (int i = 0; i < WS_COUNT; i++) {
            if (has_extension(exts, n, WS_EXTENSIONS[i])) {
                enabled[count++] = WS_EXTENSIONS[i];
                instance_systems |= 1 << i;
            }
        }
    }
#endif
    free(exts);
    /* UNI_GPU_VALIDATE=1 turns on Khronos's validation layer where it is installed. */
    const char *layer = "VK_LAYER_KHRONOS_validation";
    uint32_t layer_count = 0;
    const char *validate = getenv("UNI_GPU_VALIDATE");
    if (validate && strcmp(validate, "1") == 0 && layers) {
        uint32_t nl = 0;
        layers(&nl, NULL);
        VkLayerProperties *props = calloc(nl ? nl : 1, sizeof *props);
        layers(&nl, props);
        for (uint32_t i = 0; i < nl; i++) {
            if (strcmp(props[i].layerName, layer) == 0) layer_count = 1;
        }
        free(props);
    }
    VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .pApplicationName = "uni", .pEngineName = "uni ui", .apiVersion = VK_API_VERSION_1_0};
    VkInstanceCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
        .flags = flags,
        .pApplicationInfo = &app,
        .enabledLayerCount = layer_count,
        .ppEnabledLayerNames = &layer,
        .enabledExtensionCount = count,
        .ppEnabledExtensionNames = enabled,
    };
    CHECK(create(&info, NULL, out), "vkCreateInstance");
    return 0;
}

/* The process's Vulkan instance, made by the first device opened and kept until the process
 * ends: a driver loaded and unloaded again leaves threads' memory behind (lavapipe does), and
 * an instance is cheap to keep. */
static pthread_mutex_t instance_lock = PTHREAD_MUTEX_INITIALIZER;
static void *instance_library;
static PFN_vkGetInstanceProcAddr instance_proc;
static VkInstance instance;

static int make_instance(G *g) {
    pthread_mutex_lock(&instance_lock);
    int failed = 0;
    if (!instance) {
        instance_library = load_library();
        if (!instance_library) {
            snprintf(g->error, sizeof g->error, "no Vulkan library on this machine (libvulkan); install a Vulkan driver, such as Mesa's");
            failed = -1;
        } else {
            g->vkGetInstanceProcAddr = (PFN_vkGetInstanceProcAddr)dlsym(instance_library, "vkGetInstanceProcAddr");
            if (!g->vkGetInstanceProcAddr) {
                snprintf(g->error, sizeof g->error, "the Vulkan library has no vkGetInstanceProcAddr");
                failed = -1;
            } else if (create_instance(g, &instance) == 0) {
                instance_proc = g->vkGetInstanceProcAddr;
            } else {
                instance = VK_NULL_HANDLE;
                failed = -1;
            }
        }
    }
    g->vkGetInstanceProcAddr = instance_proc;
    g->instance = instance;
    pthread_mutex_unlock(&instance_lock);
    if (failed) return -1;
#define LOAD(name)                                                                                 \
    g->name = (PFN_##name)g->vkGetInstanceProcAddr(g->instance, #name);                            \
    if (!g->name) {                                                                                \
        snprintf(g->error, sizeof g->error, "the Vulkan loader has no %s", #name);                 \
        return -1;                                                                                 \
    }
    FUNCTIONS(LOAD)
#undef LOAD
#define LOAD_OPTIONAL(name) g->name = (PFN_##name)g->vkGetInstanceProcAddr(g->instance, #name);
    WSI_FUNCTIONS(LOAD_OPTIONAL)
#undef LOAD_OPTIONAL
    return 0;
}

/* How much a device is wanted: a GPU of the machine before a software one, unless `software`;
 * UNI_GPU_DEVICE, when set, picks the first whose name contains it. */
static int rank(const VkPhysicalDeviceProperties *p, int software) {
    const char *want = getenv("UNI_GPU_DEVICE");
    if (want && *want) return strstr(p->deviceName, want) ? 10 : -1;
    switch (p->deviceType) {
    case VK_PHYSICAL_DEVICE_TYPE_CPU: return software ? 5 : 1;
    case VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU: return 4;
    case VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU: return 3;
    case VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU: return 2;
    default: return 0;
    }
}

static int pick_device(G *g, int software) {
    uint32_t n = 0;
    CHECK(g->vkEnumeratePhysicalDevices(g->instance, &n, NULL), "vkEnumeratePhysicalDevices");
    if (n == 0) {
        snprintf(g->error, sizeof g->error, "Vulkan found no device");
        return -1;
    }
    VkPhysicalDevice *list = calloc(n, sizeof *list);
    g->vkEnumeratePhysicalDevices(g->instance, &n, list);
    int best = -1;
    for (uint32_t i = 0; i < n; i++) {
        VkPhysicalDeviceProperties p;
        g->vkGetPhysicalDeviceProperties(list[i], &p);
        uint32_t nf = 0;
        g->vkGetPhysicalDeviceQueueFamilyProperties(list[i], &nf, NULL);
        VkQueueFamilyProperties fams[16];
        if (nf > 16) nf = 16;
        g->vkGetPhysicalDeviceQueueFamilyProperties(list[i], &nf, fams);
        int family = -1;
        for (uint32_t f = 0; f < nf; f++) {
            if (fams[f].queueFlags & VK_QUEUE_GRAPHICS_BIT) {
                family = (int)f;
                break;
            }
        }
        int r = rank(&p, software);
        if (family < 0 || r < 0 || r <= best) continue;
        best = r;
        g->physical = list[i];
        g->family = (uint32_t)family;
        g->software = p.deviceType == VK_PHYSICAL_DEVICE_TYPE_CPU;
        snprintf(g->name, sizeof g->name, "%s", p.deviceName);
    }
    free(list);
    if (best < 0) {
        const char *want = getenv("UNI_GPU_DEVICE");
        if (want && *want) snprintf(g->error, sizeof g->error, "no Vulkan device's name contains \"%s\" (UNI_GPU_DEVICE)", want);
        else snprintf(g->error, sizeof g->error, "Vulkan found no device that draws");
        return -1;
    }
    g->vkGetPhysicalDeviceMemoryProperties(g->physical, &g->memory);
    return 0;
}

static int make_device(G *g) {
    float priority = 1.0f;
    VkDeviceQueueCreateInfo queue = {.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = g->family, .queueCount = 1, .pQueuePriorities = &priority};
    uint32_t n = 0;
    g->vkEnumerateDeviceExtensionProperties(g->physical, NULL, &n, NULL);
    VkExtensionProperties *exts = calloc(n ? n : 1, sizeof *exts);
    g->vkEnumerateDeviceExtensionProperties(g->physical, NULL, &n, exts);
    const char *enabled[2];
    uint32_t count = 0;
    /* A driver that is not quite conformant asks for this to be turned on. */
    if (has_extension(exts, n, "VK_KHR_portability_subset")) enabled[count++] = "VK_KHR_portability_subset";
    if (instance_systems && g->vkCreateSwapchainKHR && has_extension(exts, n, "VK_KHR_swapchain")) {
        enabled[count++] = "VK_KHR_swapchain";
        g->swapchain = 1;
    }
    free(exts);
    VkDeviceCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &queue,
        .enabledExtensionCount = count,
        .ppEnabledExtensionNames = enabled,
    };
    CHECK(g->vkCreateDevice(g->physical, &info, NULL, &g->device), "vkCreateDevice");
    g->vkGetDeviceQueue(g->device, g->family, 0, &g->queue);
    VkCommandPoolCreateInfo pool = {.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, .queueFamilyIndex = g->family};
    CHECK(g->vkCreateCommandPool(g->device, &pool, NULL, &g->pool), "vkCreateCommandPool");
    for (int i = 0; i < FRAMES; i++) {
        Slot *s = &g->slots[i];
        VkCommandBufferAllocateInfo alloc = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = g->pool, .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY, .commandBufferCount = 1};
        CHECK(g->vkAllocateCommandBuffers(g->device, &alloc, &s->cmd), "vkAllocateCommandBuffers");
        VkFenceCreateInfo fence = {.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
        CHECK(g->vkCreateFence(g->device, &fence, NULL, &s->fence), "vkCreateFence");
    }
    g->cur = &g->slots[0];
    return 0;
}

static int make_pass(G *g, VkAttachmentLoadOp load, VkRenderPass *out) {
    VkAttachmentDescription color = {
        .format = COLOR,
        .samples = VK_SAMPLE_COUNT_1_BIT,
        .loadOp = load,
        .storeOp = VK_ATTACHMENT_STORE_OP_STORE,
        .stencilLoadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        .stencilStoreOp = VK_ATTACHMENT_STORE_OP_DONT_CARE,
        .initialLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        .finalLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
    };
    VkAttachmentReference ref = {0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
    VkSubpassDescription sub = {.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS, .colorAttachmentCount = 1, .pColorAttachments = &ref};
    VkSubpassDependency deps[2] = {
        {VK_SUBPASS_EXTERNAL, 0, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_GRAPHICS_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT, 0},
        {0, VK_SUBPASS_EXTERNAL, VK_PIPELINE_STAGE_ALL_GRAPHICS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT, 0},
    };
    VkRenderPassCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
        .attachmentCount = 1,
        .pAttachments = &color,
        .subpassCount = 1,
        .pSubpasses = &sub,
        .dependencyCount = 2,
        .pDependencies = deps,
    };
    CHECK(g->vkCreateRenderPass(g->device, &info, NULL, out), "vkCreateRenderPass");
    return 0;
}

typedef struct {
    const uint32_t *vs;
    size_t vs_size;
    const uint32_t *fs;
    size_t fs_size;
    int vec4s;      /* attributes of an instance, or of a vertex for paths */
    int per_vertex; /* a triangle list of vertices, not instanced quads */
    int blend;      /* premultiplied source-over; otherwise the source replaces */
} Spec;

#define SPV(name) name, sizeof name

static const Spec SPECS[P_COUNT] = {
    [P_QUAD] = {SPV(uni_gpu_spv_quad_vert), SPV(uni_gpu_spv_quad_frag), 6, 0, 1},
    [P_SHADOW] = {SPV(uni_gpu_spv_shadow_vert), SPV(uni_gpu_spv_shadow_frag), 6, 0, 1},
    [P_UNDERLINE] = {SPV(uni_gpu_spv_underline_vert), SPV(uni_gpu_spv_underline_frag), 3, 0, 1},
    [P_MONO] = {SPV(uni_gpu_spv_mono_vert), SPV(uni_gpu_spv_mono_frag), 4, 0, 1},
    [P_POLY] = {SPV(uni_gpu_spv_poly_vert), SPV(uni_gpu_spv_poly_frag), 4, 0, 1},
    [P_PATH] = {SPV(uni_gpu_spv_path_vert), SPV(uni_gpu_spv_path_frag), 2, 1, 1},
    [P_GRADIENT] = {SPV(uni_gpu_spv_gradient_vert), SPV(uni_gpu_spv_gradient_frag), 14, 0, 1},
    [P_COPY] = {SPV(uni_gpu_spv_rect_vert), SPV(uni_gpu_spv_copy_frag), 0, 0, 0},
    [P_BLUR] = {SPV(uni_gpu_spv_rect_vert), SPV(uni_gpu_spv_blur_frag), 0, 0, 0},
    [P_LAYER] = {SPV(uni_gpu_spv_rect_vert), SPV(uni_gpu_spv_layer_frag), 0, 0, 1},
    [P_BACKDROP] = {SPV(uni_gpu_spv_rect_vert), SPV(uni_gpu_spv_backdrop_frag), 0, 0, 1},
};

static int make_module(G *g, const uint32_t *code, size_t size, VkShaderModule *out) {
    VkShaderModuleCreateInfo info = {.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = size, .pCode = code};
    CHECK(g->vkCreateShaderModule(g->device, &info, NULL, out), "vkCreateShaderModule");
    return 0;
}

static int make_pipeline(G *g, const Spec *s, VkPipeline *out) {
    VkShaderModule vs = VK_NULL_HANDLE, fs = VK_NULL_HANDLE;
    if (make_module(g, s->vs, s->vs_size, &vs) || make_module(g, s->fs, s->fs_size, &fs)) {
        if (vs) g->vkDestroyShaderModule(g->device, vs, NULL);
        return -1;
    }
    VkPipelineShaderStageCreateInfo stages[2] = {
        {.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_VERTEX_BIT, .module = vs, .pName = "main"},
        {.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_FRAGMENT_BIT, .module = fs, .pName = "main"},
    };
    VkVertexInputBindingDescription binding = {0, (uint32_t)(s->vec4s * 16), s->per_vertex ? VK_VERTEX_INPUT_RATE_VERTEX : VK_VERTEX_INPUT_RATE_INSTANCE};
    VkVertexInputAttributeDescription attrs[16];
    for (int i = 0; i < s->vec4s; i++) {
        attrs[i] = (VkVertexInputAttributeDescription){(uint32_t)i, 0, VK_FORMAT_R32G32B32A32_SFLOAT, (uint32_t)(i * 16)};
    }
    VkPipelineVertexInputStateCreateInfo input = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
        .vertexBindingDescriptionCount = s->vec4s ? 1 : 0,
        .pVertexBindingDescriptions = &binding,
        .vertexAttributeDescriptionCount = (uint32_t)s->vec4s,
        .pVertexAttributeDescriptions = attrs,
    };
    VkPipelineInputAssemblyStateCreateInfo assembly = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
        .topology = s->per_vertex ? VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST : VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP,
    };
    VkPipelineViewportStateCreateInfo viewport = {.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, .viewportCount = 1, .scissorCount = 1};
    VkPipelineRasterizationStateCreateInfo raster = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
        .polygonMode = VK_POLYGON_MODE_FILL,
        .cullMode = VK_CULL_MODE_NONE,
        .frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE,
        .lineWidth = 1.0f,
    };
    VkPipelineMultisampleStateCreateInfo multisample = {.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = VK_SAMPLE_COUNT_1_BIT};
    /* Premultiplied alpha, source over, for colour and for alpha alike: two translucent fills
     * over a transparent surface leave it translucent, not opaque. */
    VkPipelineColorBlendAttachmentState blend = {
        .blendEnable = s->blend ? VK_TRUE : VK_FALSE,
        .srcColorBlendFactor = VK_BLEND_FACTOR_ONE,
        .dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
        .colorBlendOp = VK_BLEND_OP_ADD,
        .srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE,
        .dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
        .alphaBlendOp = VK_BLEND_OP_ADD,
        .colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT,
    };
    VkPipelineColorBlendStateCreateInfo blending = {.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = 1, .pAttachments = &blend};
    VkDynamicState dynamic[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dyn = {.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO, .dynamicStateCount = 2, .pDynamicStates = dynamic};
    VkGraphicsPipelineCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
        .stageCount = 2,
        .pStages = stages,
        .pVertexInputState = &input,
        .pInputAssemblyState = &assembly,
        .pViewportState = &viewport,
        .pRasterizationState = &raster,
        .pMultisampleState = &multisample,
        .pColorBlendState = &blending,
        .pDynamicState = &dyn,
        .layout = g->layout,
        .renderPass = g->pass_load,
        .subpass = 0,
    };
    VkResult r = g->vkCreateGraphicsPipelines(g->device, VK_NULL_HANDLE, 1, &info, NULL, out);
    g->vkDestroyShaderModule(g->device, vs, NULL);
    g->vkDestroyShaderModule(g->device, fs, NULL);
    if (r != VK_SUCCESS) return fail(g, "vkCreateGraphicsPipelines", r);
    return 0;
}

/* The descriptor sets of a frame, made again each frame. */
static int make_descriptors(G *g, VkDescriptorPool *out) {
    VkDescriptorPoolSize sizes[2] = {{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 256}, {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 768}};
    VkDescriptorPoolCreateInfo pool = {.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 256, .poolSizeCount = 2, .pPoolSizes = sizes};
    CHECK(g->vkCreateDescriptorPool(g->device, &pool, NULL, out), "vkCreateDescriptorPool");
    return 0;
}

static int make_pipelines(G *g) {
    VkDescriptorSetLayoutBinding bindings[4] = {
        {0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, NULL},
        {1, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, NULL},
        {2, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, NULL},
        {3, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, NULL},
    };
    VkDescriptorSetLayoutCreateInfo set = {.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 4, .pBindings = bindings};
    CHECK(g->vkCreateDescriptorSetLayout(g->device, &set, NULL, &g->set_layout), "vkCreateDescriptorSetLayout");
    VkPushConstantRange push = {VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, PUSH_FLOATS * 4};
    VkPipelineLayoutCreateInfo layout = {.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &g->set_layout, .pushConstantRangeCount = 1, .pPushConstantRanges = &push};
    CHECK(g->vkCreatePipelineLayout(g->device, &layout, NULL, &g->layout), "vkCreatePipelineLayout");
    for (int i = 0; i < P_COUNT; i++) {
        if (make_pipeline(g, &SPECS[i], &g->pipelines[i])) return -1;
    }
    if (make_descriptors(g, &g->slots[0].descriptors)) return -1;
    VkSamplerCreateInfo sampler = {
        .sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
        .magFilter = VK_FILTER_LINEAR,
        .minFilter = VK_FILTER_LINEAR,
        .mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST,
        .addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .maxLod = 0.0f,
    };
    CHECK(g->vkCreateSampler(g->device, &sampler, NULL, &g->sampler), "vkCreateSampler");
    return 0;
}

/* Copies rows of pixels into a texture through the staging buffer: `tiles` are x, y, width,
 * height in the image of `width` pixels of `bpp` bytes, or the whole of it when null. */
static int upload(G *g, Tex *t, int32_t width, int32_t bpp, const uint8_t *pixels, const int32_t *tiles, int32_t n) {
    /* The frames in flight may read the texture, and the staging buffer is the first slot's. */
    if (settle(g)) return -1;
    int32_t whole[4] = {0, 0, t->w, t->h};
    if (!tiles) {
        tiles = whole;
        n = 1;
    }
    VkDeviceSize bytes = 0;
    for (int32_t i = 0; i < n; i++) bytes += (VkDeviceSize)tiles[i * 4 + 2] * tiles[i * 4 + 3] * bpp;
    if (buf_reserve(g, &g->staging, bytes, VK_BUFFER_USAGE_TRANSFER_SRC_BIT)) return -1;
    VkBufferImageCopy *regions = calloc((size_t)(n ? n : 1), sizeof *regions);
    VkDeviceSize at = 0;
    uint32_t used = 0;
    for (int32_t i = 0; i < n; i++) {
        int32_t x = tiles[i * 4], y = tiles[i * 4 + 1], w = tiles[i * 4 + 2], h = tiles[i * 4 + 3];
        if (w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > t->w || y + h > t->h) continue;
        for (int32_t row = 0; row < h; row++) {
            memcpy((uint8_t *)g->staging.map + at + (VkDeviceSize)row * w * bpp, pixels + ((size_t)(y + row) * width + x) * bpp, (size_t)w * bpp);
        }
        regions[used++] = (VkBufferImageCopy){
            .bufferOffset = at,
            .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
            .imageOffset = {x, y, 0},
            .imageExtent = {(uint32_t)w, (uint32_t)h, 1},
        };
        at += (VkDeviceSize)w * h * bpp;
    }
    int result = 0;
    if (used > 0 && begin(g) == 0) {
        transition(g, g->cur->cmd, t, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
        g->vkCmdCopyBufferToImage(g->cur->cmd, g->staging.buffer, t->image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, used, regions);
        transition(g, g->cur->cmd, t, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        result = submit(g);
    } else if (used > 0) {
        result = -1;
    }
    free(regions);
    return result;
}

#if defined(__ANDROID__)
/* Copies the staging buffer, written with all of a texture's pixels, into the texture. */
static int send_staged(G *g, Tex *t) {
    VkBufferImageCopy region = {.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, .imageExtent = {(uint32_t)t->w, (uint32_t)t->h, 1}};
    if (begin(g)) return -1;
    transition(g, g->cur->cmd, t, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
    g->vkCmdCopyBufferToImage(g->cur->cmd, g->staging.buffer, t->image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    transition(g, g->cur->cmd, t, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    return submit(g);
}
#endif

void uni_gpu_close(G *g);

/* Opens the first device that draws, a software one first when `software` (as tests want,
 * for the same pixels everywhere). Returns null with the reason in `error`. */
int64_t uni_gpu_clock_us(void);

/* With `UNI_UI_TRACE=1`, a line on standard error for a step of opening a device, as
 * compiler/std/ui.uni writes for the steps of a frame. Gives the time it ended. */
static int64_t trace_open(const char *what, int64_t since) {
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("UNI_UI_TRACE");
        on = e && strcmp(e, "1") == 0;
    }
    int64_t now = uni_gpu_clock_us();
    if (on && since > 0) fprintf(stderr, "ui-trace %s %lldus at=%lld\n", what, (long long)(now - since), (long long)now);
    return now;
}

G *uni_gpu_open(int32_t software, char *error, int64_t error_len) {
    G *g = calloc(1, sizeof *g);
    pthread_mutex_init(&g->queue_lock, NULL);
    pthread_mutex_init(&g->present_lock, NULL);
    pthread_cond_init(&g->present_cond, NULL);
    int64_t t = trace_open("", 0);
    int failed = make_instance(g);
    t = trace_open("vk_instance", t);
    failed = failed || pick_device(g, software) || make_device(g);
    t = trace_open("vk_device", t);
    failed = failed || make_pass(g, VK_ATTACHMENT_LOAD_OP_CLEAR, &g->pass_clear) || make_pass(g, VK_ATTACHMENT_LOAD_OP_LOAD, &g->pass_load) || make_pipelines(g);
    t = trace_open("vk_pipelines", t);
    if (failed || tex_make(g, &g->dummy, 1, 1, COLOR, 0)) {
        snprintf(error, (size_t)error_len, "%s", g->error);
        uni_gpu_close(g);
        return NULL;
    }
#if defined(__GLIBC__)
    if (g->software) {
        /* A software renderer (lavapipe) allocates the vertices and bins of every draw anew,
         * megabytes for a frame of thousands of primitives. With glibc's thresholds they went
         * back to the system when freed and faulted in again the next frame: about a third of
         * the time of the thread that runs the draws. The process keeps them instead. */
        mallopt(M_MMAP_THRESHOLD, 32 * 1024 * 1024);
        mallopt(M_TRIM_THRESHOLD, 128 * 1024 * 1024);
    }
#endif
    uint8_t clear[4] = {0, 0, 0, 0};
    if (upload(g, &g->dummy, 1, 4, clear, NULL, 0)) {
        snprintf(error, (size_t)error_len, "%s", g->error);
        uni_gpu_close(g);
        return NULL;
    }
    return g;
}

void uni_gpu_close(G *g) {
    if (!g) return;
    if (g->present_started) {
        present_drain(g);
        pthread_mutex_lock(&g->present_lock);
        g->present_quit = 1;
        pthread_cond_broadcast(&g->present_cond);
        pthread_mutex_unlock(&g->present_lock);
        pthread_join(g->present_thread, NULL);
    }
    if (g->device) {
        idle(g);
        for (int i = 0; i < 2; i++) tex_free(g, &g->atlas[i]);
        for (int i = 0; i < MAX_TEXTURES; i++) tex_free(g, &g->textures[i]);
        tex_free(g, &g->dummy);
        for (int i = 0; i < FRAMES; i++) {
            Slot *s = &g->slots[i];
            buf_free(g, &s->instances);
            buf_free(g, &s->clips);
            if (s->descriptors) g->vkDestroyDescriptorPool(g->device, s->descriptors, NULL);
            if (s->fence) g->vkDestroyFence(g->device, s->fence, NULL);
            if (s->acquired) g->vkDestroySemaphore(g->device, s->acquired, NULL);
        }
        buf_free(g, &g->staging);
        buf_free(g, &g->readback);
        if (g->sampler) g->vkDestroySampler(g->device, g->sampler, NULL);
        for (int i = 0; i < P_COUNT; i++) {
            if (g->pipelines[i]) g->vkDestroyPipeline(g->device, g->pipelines[i], NULL);
        }
        if (g->layout) g->vkDestroyPipelineLayout(g->device, g->layout, NULL);
        if (g->set_layout) g->vkDestroyDescriptorSetLayout(g->device, g->set_layout, NULL);
        if (g->pass_clear) g->vkDestroyRenderPass(g->device, g->pass_clear, NULL);
        if (g->pass_load) g->vkDestroyRenderPass(g->device, g->pass_load, NULL);
        if (g->pool) g->vkDestroyCommandPool(g->device, g->pool, NULL);
        g->vkDestroyDevice(g->device, NULL);
    }
    /* The instance stays for the next device (make_instance). */
    pthread_cond_destroy(&g->present_cond);
    pthread_mutex_destroy(&g->present_lock);
    pthread_mutex_destroy(&g->queue_lock);
    free(g);
}

/* Text of the device into `buf`, which holds `cap` bytes: 0 its name, as its driver gives it;
 * 1 the reason the last call failed. Gives the text's length, which may be more than `cap`. */
int64_t uni_gpu_text(G *g, int32_t which, uint8_t *buf, int64_t cap) {
    const char *s = which == 0 ? g->name : g->error;
    int64_t n = (int64_t)strlen(s);
    if (buf && cap > 0) memcpy(buf, s, (size_t)(n < cap ? n : cap));
    return n;
}

/* Whether the device draws in software, as lavapipe does. */
int32_t uni_gpu_software(G *g) {
    return g->software;
}

/* Brings atlas `which` (0 coverage, one byte a pixel; 1 colour, four bytes, blue green red
 * alpha) to the image of `width` by `height` `pixels`: the `n` tiles given, or all of it when
 * `n` is negative or the texture had another size. */
int32_t uni_gpu_atlas(G *g, int32_t which, int32_t width, int32_t height, const uint8_t *pixels, const int32_t *tiles, int32_t n) {
    if (which < 0 || which > 1 || width <= 0 || height <= 0) return 0;
    Tex *t = &g->atlas[which];
    int32_t bpp = which == 0 ? 1 : 4;
    if (t->w != width || t->h != height) {
        if (settle(g) || tex_make(g, t, width, height, which == 0 ? VK_FORMAT_R8_UNORM : VK_FORMAT_B8G8R8A8_UNORM, 0)) return -1;
        n = -1;
    }
    if (n == 0) return 0;
    return upload(g, t, width, bpp, pixels, n < 0 ? NULL : tiles, n);
}

/* Texture `slot`, of its own and not in an atlas, to `width` by `height` `pixels` (blue,
 * green, red, alpha, premultiplied, rows of `width` pixels): what `OP_TEXTURE` draws, as
 * `Frame.texture` asks, scaled by the GPU. Made again when its size changes. */
int32_t uni_gpu_texture(G *g, int32_t slot, int32_t width, int32_t height, const uint8_t *pixels) {
    if (slot < 0 || slot >= MAX_TEXTURES) {
        snprintf(g->error, sizeof g->error, "there is no texture %d: a device has %d", (int)slot, MAX_TEXTURES);
        return -1;
    }
    if (width <= 0 || height <= 0) return 0;
    Tex *t = &g->textures[slot];
    if (t->w != width || t->h != height || !t->image) {
        if (t->image) idle(g);
        if (tex_make(g, t, width, height, VK_FORMAT_B8G8R8A8_UNORM, 0)) return -1;
    }
    return upload(g, t, width, 4, pixels, NULL, 0);
}

/* ---- Android's hardware buffers
 *
 * An `AHardwareBuffer` is memory the system's parts hand each other: a decoder's pictures, the
 * camera's, a screen's. One that the processor can read is copied into a texture. The functions
 * are looked up, as Vulkan's are, so that a program without a window links nothing for them. */

#if defined(__ANDROID__)
#include <android/hardware_buffer.h>

static struct {
    __typeof__(AHardwareBuffer_describe) *describe;
    __typeof__(AHardwareBuffer_acquire) *acquire;
    __typeof__(AHardwareBuffer_release) *release;
    __typeof__(AHardwareBuffer_lock) *lock;
    __typeof__(AHardwareBuffer_unlock) *unlock;
} buffers;
static int buffers_found;

static void find_buffers(void) {
    void *h = dlopen("libnativewindow.so", RTLD_NOW | RTLD_LOCAL);
    if (!h) return;
    *(void **)&buffers.describe = dlsym(h, "AHardwareBuffer_describe");
    *(void **)&buffers.acquire = dlsym(h, "AHardwareBuffer_acquire");
    *(void **)&buffers.release = dlsym(h, "AHardwareBuffer_release");
    *(void **)&buffers.lock = dlsym(h, "AHardwareBuffer_lock");
    *(void **)&buffers.unlock = dlsym(h, "AHardwareBuffer_unlock");
    buffers_found = buffers.describe && buffers.acquire && buffers.release && buffers.lock && buffers.unlock;
}

static int have_buffers(void) {
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, find_buffers);
    return buffers_found;
}

/* A buffer's width and height into `w` and `h`: 1, or 0 when it is not one that can be drawn. */
int32_t uni_gpu_buffer_size(void *buffer, int32_t *w, int32_t *h) {
    if (!buffer || !have_buffers()) return 0;
    AHardwareBuffer_Desc d;
    buffers.describe(buffer, &d);
    int known = d.format == AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM || d.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM;
    if (!known || d.width == 0 || d.height == 0 || d.width > 8192 || d.height > 8192) return 0;
    *w = (int32_t)d.width;
    *h = (int32_t)d.height;
    return 1;
}

void uni_gpu_buffer_keep(void *buffer) {
    if (buffer && have_buffers()) buffers.acquire(buffer);
}

void uni_gpu_buffer_drop(void *buffer) {
    if (buffer && have_buffers()) buffers.release(buffer);
}

/* A buffer's pixels into `to`, its rows together: 0, or -1 when its memory cannot be read. */
static int read_buffer(AHardwareBuffer *buffer, uint8_t *to) {
    AHardwareBuffer_Desc d;
    buffers.describe(buffer, &d);
    void *from = NULL;
    if (buffers.lock(buffer, AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN, -1, NULL, &from) != 0 || !from) return -1;
    size_t w = d.width, h = d.height;
    for (size_t i = 0; i < h; i++) memcpy(to + i * w * 4, (const uint8_t *)from + i * d.stride * 4, w * 4);
    if (d.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM) {
        for (size_t i = 3; i < w * h * 4; i += 4) to[i] = 255;
    }
    buffers.unlock(buffer, NULL);
    return 0;
}

/* Texture `slot` to a buffer's pixels as they are now. */
int32_t uni_gpu_buffer(G *g, int32_t slot, void *buffer) {
    int32_t w = 0, h = 0;
    if (slot < 0 || slot >= MAX_TEXTURES || !uni_gpu_buffer_size(buffer, &w, &h)) {
        snprintf(g->error, sizeof g->error, "the hardware buffer is not one of red, green, blue and alpha with 8 bits each");
        return -1;
    }
    Tex *t = &g->textures[slot];
    if (settle(g)) return -1;
    if (t->w != w || t->h != h || !t->image) {
        if (t->image) idle(g);
        if (tex_make(g, t, w, h, VK_FORMAT_R8G8B8A8_UNORM, 0)) return -1;
    }
    if (buf_reserve(g, &g->staging, (VkDeviceSize)w * h * 4, VK_BUFFER_USAGE_TRANSFER_SRC_BIT)) return -1;
    if (read_buffer(buffer, g->staging.map)) {
        snprintf(g->error, sizeof g->error, "the processor cannot read the hardware buffer: it must be made with AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN");
        return -1;
    }
    return send_staged(g, t);
}
#else
int32_t uni_gpu_buffer_size(void *buffer, int32_t *w, int32_t *h) {
    (void)buffer, (void)w, (void)h;
    return 0;
}

void uni_gpu_buffer_keep(void *buffer) { (void)buffer; }

void uni_gpu_buffer_drop(void *buffer) { (void)buffer; }

int32_t uni_gpu_buffer(G *g, int32_t slot, void *buffer) {
    (void)slot, (void)buffer;
    snprintf(g->error, sizeof g->error, "only Android has hardware buffers");
    return -1;
}
#endif

/* Lets texture `slot` go. */
void uni_gpu_texture_free(G *g, int32_t slot) {
    if (slot < 0 || slot >= MAX_TEXTURES || !g->textures[slot].image) return;
    idle(g);
    tex_free(g, &g->textures[slot]);
}

/* ---- Targets */

void uni_gpu_target_free(G *g, T *t) {
    if (!t) return;
    idle(g);
    if (g->read_target == t) g->read_target = NULL;
    tex_free(g, &t->color);
    for (int i = 0; i < MAX_LAYERS; i++) tex_free(g, &t->layers[i]);
    for (int i = 0; i < 2; i++) tex_free(g, &t->blur[i]);
    free(t);
}

/* An offscreen surface of `width` by `height` pixels, RGBA with 8 bits a channel. */
T *uni_gpu_target(G *g, int32_t width, int32_t height) {
    T *t = calloc(1, sizeof *t);
    t->w = width;
    t->h = height;
    if (tex_make(g, &t->color, width, height, COLOR, 1)) {
        free(t);
        return NULL;
    }
    return t;
}

/* Surface `i` of a target: 0 is the target itself, the others the layers' surfaces, made the
 * first time they are needed, of the target's size. */
static Tex *surface(G *g, T *t, int32_t i) {
    if (i == 0) return &t->color;
    if (i < 1 || i > MAX_LAYERS) return NULL;
    Tex *s = &t->layers[i - 1];
    if (!s->image && tex_make(g, s, t->w, t->h, COLOR, 1)) return NULL;
    return s;
}

static Tex *blur_texture(G *g, T *t, int32_t i) {
    Tex *s = &t->blur[i];
    if (!s->image && tex_make(g, s, t->w, t->h, COLOR, 1)) return NULL;
    return s;
}

/* ---- A frame */

typedef struct {
    G *g;
    T *t;
    Tex *current; /* the surface of the pass in progress, or null between passes */
    int pipeline;
    VkDescriptorSet sets[MAX_SETS];
    Tex *set_sources[MAX_SETS];
    Tex *set_colors[MAX_SETS];
    int set_count;
} Frame;

/* The descriptor set that gives the shaders `source` (the dummy texture when null), and as
 * the colour atlas `color` (the colour atlas itself when null). */
static VkDescriptorSet set_for(Frame *f, Tex *source, Tex *color) {
    G *g = f->g;
    if (!source) source = &g->dummy;
    for (int i = 0; i < f->set_count; i++) {
        if (f->set_sources[i] == source && f->set_colors[i] == color) return f->sets[i];
    }
    if (f->set_count == MAX_SETS) return VK_NULL_HANDLE;
    VkDescriptorSet set;
    VkDescriptorSetAllocateInfo alloc = {.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, .descriptorPool = g->cur->descriptors, .descriptorSetCount = 1, .pSetLayouts = &g->set_layout};
    if (g->vkAllocateDescriptorSets(g->device, &alloc, &set) != VK_SUCCESS) return VK_NULL_HANDLE;
    VkDescriptorBufferInfo clips = {g->cur->clips.buffer, 0, VK_WHOLE_SIZE};
    VkDescriptorImageInfo images[3];
    Tex *textures[3] = {g->atlas[0].image ? &g->atlas[0] : &g->dummy, color ? color : g->atlas[1].image ? &g->atlas[1] : &g->dummy, source};
    for (int i = 0; i < 3; i++) images[i] = (VkDescriptorImageInfo){g->sampler, textures[i]->view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
    VkWriteDescriptorSet writes[4] = {
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set, .dstBinding = 0, .descriptorCount = 1, .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .pBufferInfo = &clips},
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set, .dstBinding = 1, .descriptorCount = 1, .descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, .pImageInfo = &images[0]},
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set, .dstBinding = 2, .descriptorCount = 1, .descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, .pImageInfo = &images[1]},
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set, .dstBinding = 3, .descriptorCount = 1, .descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, .pImageInfo = &images[2]},
    };
    g->vkUpdateDescriptorSets(g->device, 4, writes, 0, NULL);
    f->sets[f->set_count] = set;
    f->set_sources[f->set_count] = source;
    f->set_colors[f->set_count] = color;
    f->set_count++;
    return set;
}

static void set_area(Frame *f, int32_t x, int32_t y, int32_t w, int32_t h) {
    VkViewport vp = {0, 0, (float)f->current->w, (float)f->current->h, 0, 1};
    f->g->vkCmdSetViewport(f->g->cur->cmd, 0, 1, &vp);
    VkRect2D scissor = {{x, y}, {(uint32_t)w, (uint32_t)h}};
    f->g->vkCmdSetScissor(f->g->cur->cmd, 0, 1, &scissor);
}

static int begin_pass(Frame *f, Tex *s, int clear, const float *color) {
    G *g = f->g;
    transition(g, g->cur->cmd, s, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
    VkClearValue value = {{{0, 0, 0, 0}}};
    if (clear && color) memcpy(value.color.float32, color, 16);
    VkRenderPassBeginInfo info = {
        .sType = VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
        .renderPass = clear ? g->pass_clear : g->pass_load,
        .framebuffer = s->framebuffer,
        .renderArea = {{0, 0}, {(uint32_t)s->w, (uint32_t)s->h}},
        .clearValueCount = clear ? 1 : 0,
        .pClearValues = &value,
    };
    g->vkCmdBeginRenderPass(g->cur->cmd, &info, VK_SUBPASS_CONTENTS_INLINE);
    f->current = s;
    f->pipeline = -1;
    set_area(f, 0, 0, s->w, s->h);
    return 0;
}

static void end_pass(Frame *f) {
    if (!f->current) return;
    f->g->vkCmdEndRenderPass(f->g->cur->cmd);
    f->current = NULL;
}

static void push(Frame *f, float *pc) {
    pc[0] = (float)f->current->w;
    pc[1] = (float)f->current->h;
    f->g->vkCmdPushConstants(f->g->cur->cmd, f->g->layout, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, PUSH_FLOATS * 4, pc);
}

static int use_with(Frame *f, int pipeline, Tex *source, Tex *color) {
    G *g = f->g;
    VkDescriptorSet set = set_for(f, source, color);
    if (!set) {
        snprintf(g->error, sizeof g->error, "the frame needs more descriptor sets than the renderer keeps");
        return -1;
    }
    if (f->pipeline != pipeline) {
        g->vkCmdBindPipeline(g->cur->cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, g->pipelines[pipeline]);
        f->pipeline = pipeline;
    }
    g->vkCmdBindDescriptorSets(g->cur->cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, g->layout, 0, 1, &set, 0, NULL);
    return 0;
}

static int use(Frame *f, int pipeline, Tex *source) {
    return use_with(f, pipeline, source, NULL);
}

/* One pass of the blur's chain: `pipeline` reads `from` and writes the rectangle (0, 0, w, h)
 * of `to`, with the parameters p1 to p3. */
static int blur_pass(Frame *f, int pipeline, Tex *from, Tex *to, int32_t w, int32_t h, const float *p1, const float *p2, const float *p3) {
    G *g = f->g;
    transition(g, g->cur->cmd, from, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    begin_pass(f, to, 0, NULL);
    set_area(f, 0, 0, w, h);
    if (use(f, pipeline, from)) return -1;
    float pc[PUSH_FLOATS] = {0};
    pc[4] = 0;
    pc[5] = 0;
    pc[6] = (float)w;
    pc[7] = (float)h;
    memcpy(pc + 8, p1, 16);
    memcpy(pc + 12, p2, 16);
    memcpy(pc + 16, p3, 16);
    push(f, pc);
    g->vkCmdDraw(g->cur->cmd, 4, 1, 0, 0);
    end_pass(f);
    return 0;
}

/* Blurs the rectangle `r` (x, y, width, height) of surface `s` with a Gaussian of deviation
 * `sigma`: halved as many times as keeps the deviation at three pixels or less (each halving
 * averaging squares of four pixels), then blurred across and down. */
static int blur(Frame *f, Tex *s, const float *r, float sigma) {
    G *g = f->g;
    T *t = f->t;
    int32_t x0 = (int32_t)floorf(r[0]), y0 = (int32_t)floorf(r[1]);
    int32_t x1 = (int32_t)ceilf(r[0] + r[2]), y1 = (int32_t)ceilf(r[1] + r[3]);
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x1 > s->w) x1 = s->w;
    if (y1 > s->h) y1 = s->h;
    t->blur_result = -1;
    if (x1 <= x0 || y1 <= y0) return 0;
    Tex *b[2] = {blur_texture(g, t, 0), blur_texture(g, t, 1)};
    if (!b[0] || !b[1]) return -1;
    int32_t factor = 1;
    float dev = sigma;
    while (dev > 3.0f && factor < 16) {
        factor *= 2;
        dev /= 2;
    }
    int32_t w = x1 - x0, h = y1 - y0;
    int k = 0;
    /* The first copy, at the full size or halved, then halvings in the blur textures. */
    float scale = factor == 1 ? 1.0f : 2.0f;
    int32_t cw = factor == 1 ? w : (w + 1) / 2, ch = factor == 1 ? h : (h + 1) / 2;
    float p1[4] = {(float)x0, (float)y0, scale, scale}, p2[4] = {(float)x0, (float)y0, (float)x1, (float)y1}, zero[4] = {0};
    if (blur_pass(f, P_COPY, s, b[0], cw, ch, p1, p2, zero)) return -1;
    for (int32_t done = factor == 1 ? 1 : 2; done < factor; done *= 2) {
        int32_t nw = (cw + 1) / 2, nh = (ch + 1) / 2;
        float q1[4] = {0, 0, 2, 2}, q2[4] = {0, 0, (float)cw, (float)ch};
        if (blur_pass(f, P_COPY, b[k], b[1 - k], nw, nh, q1, q2, zero)) return -1;
        k = 1 - k;
        cw = nw;
        ch = nh;
    }
    if (dev > 0.0f) {
        float radius = ceilf(3.0f * dev);
        float across[4] = {1, 0, dev, radius}, down[4] = {0, 1, dev, radius}, valid[4] = {0, 0, (float)cw, (float)ch};
        if (blur_pass(f, P_BLUR, b[k], b[1 - k], cw, ch, across, valid, zero)) return -1;
        if (blur_pass(f, P_BLUR, b[1 - k], b[k], cw, ch, down, valid, zero)) return -1;
    }
    transition(g, g->cur->cmd, b[k], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    t->blur_result = k;
    t->blur_x = (float)x0;
    t->blur_y = (float)y0;
    t->blur_factor = (float)factor;
    t->blur_w = (float)cw;
    t->blur_h = (float)ch;
    return 0;
}

/* Records the copy of the target's pixels into the read-back buffer. */
static void copy_out(G *g, T *t) {
    transition(g, g->cur->cmd, &t->color, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VkBufferImageCopy region = {.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, .imageExtent = {(uint32_t)t->w, (uint32_t)t->h, 1}};
    g->vkCmdCopyImageToBuffer(g->cur->cmd, t->color.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, g->readback.buffer, 1, &region);
}

/* Records a frame on target `t` in the current slot's command buffer, which it begins, and
 * ends its last pass: 0, or -1 when an operation failed (and the commands are still to be
 * submitted), or 1 when nothing was begun. */
static int record(G *g, T *t, const float *data, int64_t data_len, const float *clips, int64_t clip_count, const float *params, int64_t params_len, const int32_t *ops, int64_t ops_len) {
    if (buf_reserve(g, &g->cur->instances, (VkDeviceSize)data_len * 4, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT)) return 1;
    if (data_len > 0) memcpy(g->cur->instances.map, data, (size_t)data_len * 4);
    if (buf_reserve(g, &g->cur->clips, (VkDeviceSize)(clip_count > 0 ? clip_count : 1) * 48, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) return 1;
    if (clip_count > 0) memcpy(g->cur->clips.map, clips, (size_t)clip_count * 48);
    VkResult reset = g->vkResetDescriptorPool(g->device, g->cur->descriptors, 0);
    if (reset != VK_SUCCESS) {
        fail(g, "vkResetDescriptorPool", reset);
        return 1;
    }
    if (begin(g)) return 1;
    Frame f = {.g = g, .t = t, .pipeline = -1};
    for (int i = 0; i < 2; i++) {
        if (g->atlas[i].image && g->atlas[i].layout != VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) transition(g, g->cur->cmd, &g->atlas[i], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    }
#define PARAM(k) ((k) >= 0 && (k) < params_len ? params + (k) : NULL)
    int64_t i = 0;
    int result = 0;
    while (i < ops_len && result == 0) {
        int32_t op = ops[i];
        if (op == OP_BEGIN && i + 3 < ops_len) {
            end_pass(&f);
            Tex *s = surface(g, t, ops[i + 1]);
            if (!s) {
                result = -1;
                break;
            }
            begin_pass(&f, s, ops[i + 2] == 0, PARAM(ops[i + 3]));
            i += 4;
        } else if (op == OP_END) {
            end_pass(&f);
            i += 1;
        } else if (op == OP_DRAW && i + 3 < ops_len) {
            int32_t pipeline = ops[i + 1], first = ops[i + 2], count = ops[i + 3];
            i += 4;
            if (!f.current || pipeline < 0 || pipeline > P_GRADIENT || count <= 0) continue;
            if (use(&f, pipeline, NULL)) {
                result = -1;
                break;
            }
            float pc[PUSH_FLOATS] = {0};
            push(&f, pc);
            VkDeviceSize offset = (VkDeviceSize)first * 4;
            g->vkCmdBindVertexBuffers(g->cur->cmd, 0, 1, &g->cur->instances.buffer, &offset);
            if (SPECS[pipeline].per_vertex) g->vkCmdDraw(g->cur->cmd, (uint32_t)count, 1, 0, 0);
            else g->vkCmdDraw(g->cur->cmd, 4, (uint32_t)count, 0, 0);
        } else if (op == OP_TEXTURE && i + 3 < ops_len) {
            int32_t slot = ops[i + 1], first = ops[i + 2], count = ops[i + 3];
            i += 4;
            if (!f.current || slot < 0 || slot >= MAX_TEXTURES || !g->textures[slot].image || count <= 0) continue;
            if (use_with(&f, P_POLY, NULL, &g->textures[slot])) {
                result = -1;
                break;
            }
            float pc[PUSH_FLOATS] = {0};
            push(&f, pc);
            VkDeviceSize offset = (VkDeviceSize)first * 4;
            g->vkCmdBindVertexBuffers(g->cur->cmd, 0, 1, &g->cur->instances.buffer, &offset);
            g->vkCmdDraw(g->cur->cmd, 4, (uint32_t)count, 0, 0);
        } else if (op == OP_BLUR && i + 2 < ops_len) {
            end_pass(&f);
            Tex *s = surface(g, t, ops[i + 1]);
            const float *p = PARAM(ops[i + 2]);
            i += 3;
            if (!s || !p || blur(&f, s, p, p[4])) result = -1;
        } else if (op == OP_BACKDROP && i + 1 < ops_len) {
            const float *p = PARAM(ops[i + 1]);
            i += 2;
            if (!f.current || !p || t->blur_result < 0) continue;
            if (use(&f, P_BACKDROP, &t->blur[t->blur_result])) {
                result = -1;
                break;
            }
            float pc[PUSH_FLOATS] = {0};
            memcpy(pc + 4, p, 12 * 4); /* the rectangle, the radii, the tint */
            pc[16] = t->blur_x;
            pc[17] = t->blur_y;
            pc[18] = t->blur_factor;
            pc[19] = p[12]; /* saturation */
            pc[20] = t->blur_w;
            pc[21] = t->blur_h;
            pc[22] = p[13]; /* clip */
            push(&f, pc);
            g->vkCmdDraw(g->cur->cmd, 4, 1, 0, 0);
        } else if (op == OP_LAYER && i + 2 < ops_len) {
            Tex *s = surface(g, t, ops[i + 1]);
            const float *p = PARAM(ops[i + 2]);
            i += 3;
            if (!f.current || !s || !p || s == f.current) continue;
            /* The layer is read while its parent's pass goes on: move it out of the pass. */
            Tex *parent = f.current;
            end_pass(&f);
            transition(g, g->cur->cmd, s, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            begin_pass(&f, parent, 0, NULL);
            if (use(&f, P_LAYER, s)) {
                result = -1;
                break;
            }
            float pc[PUSH_FLOATS] = {0};
            memcpy(pc + 4, p, 4 * 4);
            pc[8] = p[4];
            pc[9] = p[5];
            push(&f, pc);
            g->vkCmdDraw(g->cur->cmd, 4, 1, 0, 0);
        } else {
            snprintf(g->error, sizeof g->error, "operation %d at word %lld is not one the renderer knows", (int)op, (long long)i);
            result = -1;
        }
    }
#undef PARAM
    end_pass(&f);
    return result;
}

/* Runs a frame on target `t`: `data` holds the instances and vertices the draws read (floats),
 * `clips` the clips (twelve floats each), `params` the other operations' numbers, and `ops`
 * the operations, in words. The frame ends with its pixels copied into the read-back buffer,
 * in the same submission, so that reading them needs no other trip to the device. */
int32_t uni_gpu_render(G *g, T *t, const float *data, int64_t data_len, const float *clips, int64_t clip_count, const float *params, int64_t params_len, const int32_t *ops, int64_t ops_len) {
    if (settle(g)) return -1;
    g->read_target = NULL;
    if (buf_reserve(g, &g->readback, (VkDeviceSize)t->w * t->h * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT)) return -1;
    int result = record(g, t, data, data_len, clips, clip_count, params, params_len, ops, ops_len);
    if (result > 0) return -1;
    if (result == 0) copy_out(g, t);
    int done = submit(g);
    if (result == 0 && done == 0) g->read_target = t;
    return result ? result : done;
}


/* Brings the target's pixels into the read-back buffer, unless its last frame put them there. */
static int read_back(G *g, T *t) {
    if (g->read_target == t) return 0;
    if (settle(g)) return -1;
    if (buf_reserve(g, &g->readback, (VkDeviceSize)t->w * t->h * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT)) return -1;
    if (begin(g)) return -1;
    copy_out(g, t);
    if (submit(g)) return -1;
    g->read_target = t;
    return 0;
}

/* Copies the target's pixels into `out`: width times height times four bytes, RGBA, alpha
 * premultiplied, rows from the top. */
int32_t uni_gpu_read(G *g, T *t, uint8_t *out) {
    if (read_back(g, t)) return -1;
    memcpy(out, g->readback.map, (size_t)t->w * t->h * 4);
    return 0;
}

/* The same into rows `stride` bytes apart, in the order blue, green, red, alpha when `bgra`
 * (the order of an X11 or Windows image of 32 bits a pixel), RGBA otherwise. */
int32_t uni_gpu_read_into(G *g, T *t, uint8_t *out, int64_t stride, int32_t bgra) {
    if (read_back(g, t)) return -1;
    const uint8_t *src = g->readback.map;
    size_t row = (size_t)t->w * 4;
    for (int32_t y = 0; y < t->h; y++) {
        const uint8_t *s = src + (size_t)y * row;
        uint8_t *d = out + (size_t)y * (size_t)stride;
        if (!bgra) {
            memcpy(d, s, row);
            continue;
        }
        for (int32_t x = 0; x < t->w; x++) {
            uint32_t p;
            memcpy(&p, s + (size_t)x * 4, 4);
            p = (p & 0xff00ff00u) | ((p & 0xffu) << 16) | ((p >> 16) & 0xffu);
            memcpy(d + (size_t)x * 4, &p, 4);
        }
    }
    return 0;
}

/* Waits until the device has drawn, and presented, every frame given to it. */
void uni_gpu_finish(G *g) {
    idle(g);
}

/* ---- Presenting in a window
 *
 * A surface is a window of X11 (by Xlib or XCB), Wayland or Android that the device presents in
 * through a swapchain (VK_KHR_surface, VK_KHR_swapchain), each optional: the instance has the
 * extensions the loader has. A frame is drawn into the surface's own target, as offscreen,
 * then blitted into the swapchain's image, which turns RGBA into the window's order, and
 * presented. Nothing waits for it: the next frame is batched and recorded while it is drawn,
 * in the other slot, and waits only for the frame before it (two in flight). */

#if UNI_GPU_WINDOWS

#define MAX_IMAGES 8

typedef struct {
    VkStructureType sType;
    const void *pNext;
    VkFlags flags;
    void *display;
    unsigned long window;
} XlibSurfaceInfo;

typedef struct {
    VkStructureType sType;
    const void *pNext;
    VkFlags flags;
    void *connection;
    uint32_t window;
} XcbSurfaceInfo;

typedef struct {
    VkStructureType sType;
    const void *pNext;
    VkFlags flags;
    void *display;
    void *surface;
} WaylandSurfaceInfo;

typedef struct {
    VkStructureType sType;
    const void *pNext;
    VkFlags flags;
    void *window;
} AndroidSurfaceInfo;

typedef VkResult(VKAPI_PTR *PFN_CreateSurface)(VkInstance, const void *, const VkAllocationCallbacks *, VkSurfaceKHR *);

typedef struct uni_gpu_surface {
    VkSurfaceKHR surface;
    VkSwapchainKHR swapchain;
    VkFormat format;
    VkExtent2D extent;
    VkPresentModeKHR mode;
    /* The frame size the swapchain was made for, and whether it must be made again. */
    int32_t asked_w, asked_h;
    int32_t stale;
    uint32_t image_count;
    VkImage images[MAX_IMAGES];
    /* Signalled when a frame drawn in each image may be presented. */
    VkSemaphore rendered[MAX_IMAGES];
    /* What frames are drawn in before they are blitted, made at the frame's size. */
    T *target;
    /* How the last present failed, when it did, other than for the window's size. */
    VkResult failed;
} S;

static void swapchain_free(G *g, S *s, int keep_swapchain) {
    for (uint32_t i = 0; i < s->image_count; i++) {
        if (s->rendered[i]) g->vkDestroySemaphore(g->device, s->rendered[i], NULL);
        s->rendered[i] = VK_NULL_HANDLE;
    }
    s->image_count = 0;
    if (!keep_swapchain && s->swapchain) {
        g->vkDestroySwapchainKHR(g->device, s->swapchain, NULL);
        s->swapchain = VK_NULL_HANDLE;
    }
}

/* Makes the swapchain, again, for frames of `w` by `h` pixels: of the window's size where the
 * window system says it (X11), else the frame's (Wayland, Android). */
static int swapchain_make(G *g, S *s, int32_t w, int32_t h) {
    idle(g);
    VkSurfaceCapabilitiesKHR caps;
    CHECK(g->vkGetPhysicalDeviceSurfaceCapabilitiesKHR(g->physical, s->surface, &caps), "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    if (!(caps.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_DST_BIT)) {
        snprintf(g->error, sizeof g->error, "the window's images cannot be copied into");
        return -1;
    }
    VkExtent2D extent = caps.currentExtent;
#if defined(__ANDROID__)
    /* Just after the phone was turned the surface still says the size it had; the window's own,
     * which the frame was made for, is the one that is shown. */
    extent.width = UINT32_MAX;
#endif
    if (extent.width == UINT32_MAX) {
        extent.width = (uint32_t)w;
        extent.height = (uint32_t)h;
        if (extent.width < caps.minImageExtent.width) extent.width = caps.minImageExtent.width;
        if (extent.height < caps.minImageExtent.height) extent.height = caps.minImageExtent.height;
        if (extent.width > caps.maxImageExtent.width) extent.width = caps.maxImageExtent.width;
        if (extent.height > caps.maxImageExtent.height) extent.height = caps.maxImageExtent.height;
    }
    s->asked_w = w;
    s->asked_h = h;
    s->stale = 0;
    if (extent.width == 0 || extent.height == 0) {
        /* Minimized: nothing is presented until the window has a size again. */
        swapchain_free(g, s, 0);
        s->extent = extent;
        return 0;
    }
    uint32_t count = caps.minImageCount + 1;
    if (caps.maxImageCount && count > caps.maxImageCount) count = caps.maxImageCount;
    if (count > MAX_IMAGES) count = MAX_IMAGES;
    VkCompositeAlphaFlagBitsKHR alpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;
    if (!(caps.supportedCompositeAlpha & alpha)) {
        alpha = VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR;
        if (!(caps.supportedCompositeAlpha & alpha)) alpha = (VkCompositeAlphaFlagBitsKHR)(caps.supportedCompositeAlpha & -caps.supportedCompositeAlpha);
    }
    /* A phone on its side: Android's driver says how the window is turned from the screen's own
     * way up. Frames are drawn the window's way up and the system turns them, where it can. */
    VkSurfaceTransformFlagBitsKHR transform = caps.currentTransform;
    if (caps.supportedTransforms & VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR) transform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
    VkSwapchainKHR old = s->swapchain;
    VkSwapchainCreateInfoKHR info = {
        .sType = VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR,
        .surface = s->surface,
        .minImageCount = count,
        .imageFormat = s->format,
        .imageColorSpace = VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
        .imageExtent = extent,
        .imageArrayLayers = 1,
        .imageUsage = VK_IMAGE_USAGE_TRANSFER_DST_BIT,
        .imageSharingMode = VK_SHARING_MODE_EXCLUSIVE,
        .preTransform = transform,
        .compositeAlpha = alpha,
        .presentMode = s->mode,
        .clipped = VK_TRUE,
        .oldSwapchain = old,
    };
    swapchain_free(g, s, 1);
    s->swapchain = VK_NULL_HANDLE;
    VkResult r = g->vkCreateSwapchainKHR(g->device, &info, NULL, &s->swapchain);
    if (old) g->vkDestroySwapchainKHR(g->device, old, NULL);
    if (r != VK_SUCCESS) {
        s->swapchain = VK_NULL_HANDLE;
        return fail(g, "vkCreateSwapchainKHR", r);
    }
    s->extent = extent;
    uint32_t n = 0;
    CHECK(g->vkGetSwapchainImagesKHR(g->device, s->swapchain, &n, NULL), "vkGetSwapchainImagesKHR");
    if (n > MAX_IMAGES) n = MAX_IMAGES;
    VkResult got = g->vkGetSwapchainImagesKHR(g->device, s->swapchain, &n, s->images);
    if (got != VK_SUCCESS && got != VK_INCOMPLETE) return fail(g, "vkGetSwapchainImagesKHR", got);
    VkSemaphoreCreateInfo sem = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    for (uint32_t i = 0; i < n; i++) {
        CHECK(g->vkCreateSemaphore(g->device, &sem, NULL, &s->rendered[i]), "vkCreateSemaphore");
        s->image_count = i + 1;
    }
    return 0;
}

void uni_gpu_surface_free(G *g, S *s) {
    if (!s) return;
    idle(g);
    swapchain_free(g, s, 0);
    if (s->surface) g->vkDestroySurfaceKHR(g->instance, s->surface, NULL);
    if (s->target) uni_gpu_target_free(g, s->target);
    free(s);
}

/* A window that the device presents frames in: of window system `system` (0 Xlib, 1 XCB, 2
 * Wayland, 3 Android), its connection to the display (Xlib's `Display *`, XCB's `xcb_connection_t *`,
 * `struct wl_display *`; on Android the window itself, an `ANativeWindow *`) and the window (an
 * X11 window's id, or a `struct wl_surface *`).
 * Frames wait for the display's refresh (FIFO), or with `mailbox` replace a frame not yet
 * shown where the window system can. Null with the reason in the device's error. */
S *uni_gpu_surface(G *g, int32_t system, void *display, uint64_t window, int32_t mailbox) {
    static const char *const names[WS_COUNT] = {"vkCreateXlibSurfaceKHR", "vkCreateXcbSurfaceKHR", "vkCreateWaylandSurfaceKHR", "vkCreateAndroidSurfaceKHR"};
    if (system < 0 || system >= WS_COUNT) {
        snprintf(g->error, sizeof g->error, "no window system %d", (int)system);
        return NULL;
    }
    PFN_CreateSurface create = (instance_systems & (1 << system)) ? (PFN_CreateSurface)g->vkGetInstanceProcAddr(g->instance, names[system]) : NULL;
    if (!create || !g->swapchain) {
        snprintf(g->error, sizeof g->error, "the Vulkan driver does not present in %s windows (%s, VK_KHR_swapchain)", system == WS_ANDROID ? "Android" : system == WS_WAYLAND ? "Wayland" : "X11", WS_EXTENSIONS[system]);
        return NULL;
    }
    S *s = calloc(1, sizeof *s);
    VkResult r;
    if (system == WS_XLIB) {
        XlibSurfaceInfo info = {VK_STRUCTURE_TYPE_XLIB_SURFACE_CREATE_INFO_KHR, NULL, 0, display, (unsigned long)window};
        r = create(g->instance, &info, NULL, &s->surface);
    } else if (system == WS_XCB) {
        XcbSurfaceInfo info = {VK_STRUCTURE_TYPE_XCB_SURFACE_CREATE_INFO_KHR, NULL, 0, display, (uint32_t)window};
        r = create(g->instance, &info, NULL, &s->surface);
    } else if (system == WS_ANDROID) {
        AndroidSurfaceInfo info = {VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR, NULL, 0, display};
        r = create(g->instance, &info, NULL, &s->surface);
    } else {
        WaylandSurfaceInfo info = {VK_STRUCTURE_TYPE_WAYLAND_SURFACE_CREATE_INFO_KHR, NULL, 0, display, (void *)(uintptr_t)window};
        r = create(g->instance, &info, NULL, &s->surface);
    }
    if (r != VK_SUCCESS) {
        fail(g, "creating the window's surface", r);
        free(s);
        return NULL;
    }
    VkBool32 supported = VK_FALSE;
    g->vkGetPhysicalDeviceSurfaceSupportKHR(g->physical, g->family, s->surface, &supported);
    uint32_t n = 0;
    g->vkGetPhysicalDeviceSurfaceFormatsKHR(g->physical, s->surface, &n, NULL);
    if (!supported || n == 0) {
        snprintf(g->error, sizeof g->error, "%s cannot present in this window", g->name);
        uni_gpu_surface_free(g, s);
        return NULL;
    }
    /* The window's order of 8-bit channels, not sRGB-encoding (the frame's colours are already
     * as the screen shows them), else its first format. */
    VkSurfaceFormatKHR *formats = calloc(n, sizeof *formats);
    g->vkGetPhysicalDeviceSurfaceFormatsKHR(g->physical, s->surface, &n, formats);
    s->format = formats[0].format == VK_FORMAT_UNDEFINED ? VK_FORMAT_B8G8R8A8_UNORM : formats[0].format;
    for (uint32_t i = 0; i < n; i++) {
        if (formats[i].format == VK_FORMAT_B8G8R8A8_UNORM || formats[i].format == VK_FORMAT_R8G8B8A8_UNORM) {
            s->format = formats[i].format;
            break;
        }
    }
    free(formats);
    s->mode = VK_PRESENT_MODE_FIFO_KHR;
    if (mailbox) {
        uint32_t m = 0;
        g->vkGetPhysicalDeviceSurfacePresentModesKHR(g->physical, s->surface, &m, NULL);
        VkPresentModeKHR modes[16];
        if (m > 16) m = 16;
        g->vkGetPhysicalDeviceSurfacePresentModesKHR(g->physical, s->surface, &m, modes);
        for (uint32_t i = 0; i < m; i++) {
            if (modes[i] == VK_PRESENT_MODE_MAILBOX_KHR) s->mode = VK_PRESENT_MODE_MAILBOX_KHR;
        }
    }
    s->stale = 1;
    return s;
}

/* Whether a surface presents in mailbox mode (1) or waits for each refresh (0). */
int32_t uni_gpu_surface_mailbox(G *g, S *s) {
    (void)g;
    return s->mode == VK_PRESENT_MODE_MAILBOX_KHR;
}

static void image_barrier(G *g, VkImage image, VkImageLayout from, VkImageLayout to, VkAccessFlags src, VkAccessFlags dst, VkPipelineStageFlags src_stage, VkPipelineStageFlags dst_stage) {
    VkImageMemoryBarrier b = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
        .srcAccessMask = src,
        .dstAccessMask = dst,
        .oldLayout = from,
        .newLayout = to,
        .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .image = image,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
    g->vkCmdPipelineBarrier(g->cur->cmd, src_stage, dst_stage, 0, 0, NULL, 0, NULL, 1, &b);
}

/* Whether a surface that presents, but not as it best could, needs its swapchain made again. Not
 * on Android, whose driver says so of every frame that the system turns, on a phone on its side
 * (`swapchain_make`): a new swapchain would be told the same. */
#if defined(__ANDROID__)
#define STALE_SUBOPTIMAL 0
#else
#define STALE_SUBOPTIMAL 1
#endif

/* The thread that presents: each frame given, as soon as it is given. */
static void *present_main(void *arg) {
    G *g = arg;
    pthread_mutex_lock(&g->present_lock);
    for (;;) {
        while (!g->present_surface && !g->present_quit) pthread_cond_wait(&g->present_cond, &g->present_lock);
        S *s = g->present_surface;
        if (!s) break;
        uint32_t image = g->present_image;
        pthread_mutex_unlock(&g->present_lock);
        VkPresentInfoKHR info = {
            .sType = VK_STRUCTURE_TYPE_PRESENT_INFO_KHR,
            .waitSemaphoreCount = 1,
            .pWaitSemaphores = &s->rendered[image],
            .swapchainCount = 1,
            .pSwapchains = &s->swapchain,
            .pImageIndices = &image,
        };
        pthread_mutex_lock(&g->queue_lock);
        VkResult r = g->vkQueuePresentKHR(g->queue, &info);
        pthread_mutex_unlock(&g->queue_lock);
        int stale = r == VK_ERROR_OUT_OF_DATE_KHR || (r == VK_SUBOPTIMAL_KHR && STALE_SUBOPTIMAL);
        pthread_mutex_lock(&g->present_lock);
        if (stale) s->stale = 1;
        else if (r != VK_SUCCESS && r != VK_SUBOPTIMAL_KHR) s->failed = r;
        g->present_surface = NULL;
        pthread_cond_broadcast(&g->present_cond);
    }
    pthread_mutex_unlock(&g->present_lock);
    return NULL;
}

/* Gives the thread that presents image `image` of the surface, starting it the first time. */
static int present_async(G *g, S *s, uint32_t image) {
    pthread_mutex_lock(&g->present_lock);
    if (!g->present_started) {
        if (pthread_create(&g->present_thread, NULL, present_main, g) != 0) {
            pthread_mutex_unlock(&g->present_lock);
            snprintf(g->error, sizeof g->error, "cannot start the thread that presents frames");
            return -1;
        }
        g->present_started = 1;
    }
    g->present_surface = s;
    g->present_image = image;
    pthread_cond_broadcast(&g->present_cond);
    pthread_mutex_unlock(&g->present_lock);
    return 0;
}

/* The window's next image, into `image`: 0, or 1 when it has none to give (minimized, or
 * changed size and asked for no frame of the new one yet), or -1. The frame before has been
 * presented (the swapchain is used by one thread at a time). */
static int acquire(G *g, S *s, int32_t width, int32_t height, uint32_t *image) {
    present_drain(g);
    if (s->failed) {
        VkResult failed = s->failed;
        s->failed = VK_SUCCESS;
        return fail(g, "vkQueuePresentKHR", failed);
    }
    for (int attempt = 0; attempt < 2; attempt++) {
        /* Without a swapchain the window was minimized: is it still? */
        if ((s->stale || !s->swapchain) && swapchain_make(g, s, width, height)) return -1;
        if (!s->swapchain) return 1;
        pthread_mutex_lock(&g->queue_lock);
        VkResult r = g->vkAcquireNextImageKHR(g->device, s->swapchain, UINT64_MAX, g->cur->acquired, VK_NULL_HANDLE, image);
        pthread_mutex_unlock(&g->queue_lock);
        if (r == VK_SUBOPTIMAL_KHR) s->stale |= STALE_SUBOPTIMAL;
        else if (r == VK_ERROR_OUT_OF_DATE_KHR) {
            s->stale = 1;
            continue;
        } else if (r != VK_SUCCESS) return fail(g, "vkAcquireNextImageKHR", r);
        if (*image >= s->image_count) {
            snprintf(g->error, sizeof g->error, "the window gave image %u of %u", *image, s->image_count);
            return -1;
        }
        return 0;
    }
    return 1;
}

/* Draws a frame of `width` by `height` pixels (the operations as `uni_gpu_render` takes them)
 * in the window's next image and presents it, without waiting for it to be drawn: the frame
 * is recorded while the one before is drawn, waits for it to be presented, and is given to
 * the thread that presents. 0 when given, 1 when the window had no image to show it in
 * (minimized, or resized and its next frame will be), -1 on an error. */
int32_t uni_gpu_present(G *g, S *s, int32_t width, int32_t height, const float *data, int64_t data_len, const float *clips, int64_t clip_count, const float *params, int64_t params_len, const int32_t *ops, int64_t ops_len) {
    if (width <= 0 || height <= 0) return 1;
    if (!s->target || s->target->w != width || s->target->h != height) {
        T *old = s->target;
        s->target = NULL;
        if (old) uni_gpu_target_free(g, old);
        s->target = uni_gpu_target(g, width, height);
        if (!s->target) return -1;
    }
    if (s->asked_w != width || s->asked_h != height) s->stale = 1;
    /* The slot after the last one presented: its frame, the one before the last, is waited for. */
    int index = g->next_slot;
    if (wait_slot(g, index)) return -1;
    g->cur = &g->slots[index];
    Slot *slot = g->cur;
    if (!slot->descriptors && make_descriptors(g, &slot->descriptors)) return -1;
    if (!slot->acquired) {
        VkSemaphoreCreateInfo sem = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
        CHECK(g->vkCreateSemaphore(g->device, &sem, NULL, &slot->acquired), "vkCreateSemaphore");
    }
    T *t = s->target;
    int result = record(g, t, data, data_len, clips, clip_count, params, params_len, ops, ops_len);
    if (result > 0 && begin(g)) return -1;
    uint32_t image = 0;
    int got = acquire(g, s, width, height, &image);
    if (got != 0) {
        /* Nothing to show it in: the frame is drawn all the same, as the layouts of its
         * textures were followed as it was recorded. */
        if (submit_with(g, VK_NULL_HANDLE, VK_NULL_HANDLE, 1)) return -1;
        g->next_slot = (index + 1) % FRAMES;
        return got < 0 ? -1 : 1;
    }
    /* The frame into the window's image: what it does not cover (a frame of another size than
     * the window's, while it is resized) is black. */
    VkImage dst = s->images[image];
    transition(g, g->cur->cmd, &t->color, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    image_barrier(g, dst, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 0, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    int32_t w = t->w < (int32_t)s->extent.width ? t->w : (int32_t)s->extent.width;
    int32_t h = t->h < (int32_t)s->extent.height ? t->h : (int32_t)s->extent.height;
    if (w != (int32_t)s->extent.width || h != (int32_t)s->extent.height) {
        VkClearColorValue black = {{0, 0, 0, 1}};
        VkImageSubresourceRange range = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        g->vkCmdClearColorImage(g->cur->cmd, dst, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, &black, 1, &range);
        image_barrier(g, dst, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    }
    VkImageBlit blit = {
        .srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
        .srcOffsets = {{0, 0, 0}, {w, h, 1}},
        .dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
        .dstOffsets = {{0, 0, 0}, {w, h, 1}},
    };
    g->vkCmdBlitImage(g->cur->cmd, t->color.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, dst, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &blit, VK_FILTER_NEAREST);
    image_barrier(g, dst, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR, VK_ACCESS_TRANSFER_WRITE_BIT, 0, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT);
    if (submit_with(g, slot->acquired, s->rendered[image], 1)) return -1;
    g->next_slot = (index + 1) % FRAMES;
    if (g->read_target == t) g->read_target = NULL;
    if (present_async(g, s, image)) return -1;
    return result < 0 ? -1 : 0;
}

#else

/* Apple's systems present with Metal (compiler/std/ui/metal.uni). */
typedef struct uni_gpu_surface S;

S *uni_gpu_surface(G *g, int32_t system, void *display, uint64_t window, int32_t mailbox) {
    (void)system, (void)display, (void)window, (void)mailbox;
    snprintf(g->error, sizeof g->error, "Vulkan presents in no window on Apple's systems");
    return NULL;
}

void uni_gpu_surface_free(G *g, S *s) { (void)g, (void)s; }

int32_t uni_gpu_surface_mailbox(G *g, S *s) {
    (void)g, (void)s;
    return 0;
}

int32_t uni_gpu_present(G *g, S *s, int32_t width, int32_t height, const float *data, int64_t data_len, const float *clips, int64_t clip_count, const float *params, int64_t params_len, const int32_t *ops, int64_t ops_len) {
    (void)s, (void)width, (void)height, (void)data, (void)data_len, (void)clips, (void)clip_count, (void)params, (void)params_len, (void)ops, (void)ops_len;
    snprintf(g->error, sizeof g->error, "Vulkan presents in no window on Apple's systems");
    return -1;
}

#endif

/* The Metal Shading Language of stage `which`, in build.py's order, for the Metal backend
 * (compiler/std/ui/metal.uni), which compiles it; null elsewhere than on Apple's systems. */
const char *uni_gpu_msl(int32_t which) {
#if defined(__APPLE__) && !defined(UNI_GPU_NO_MSL)
    if (which >= 0 && which < (int32_t)(sizeof uni_gpu_msl_sources / sizeof *uni_gpu_msl_sources)) return uni_gpu_msl_sources[which];
#endif
    (void)which;
    return NULL;
}

#if !defined(__APPLE__)
/* The shaders compiled into a Metal library: on Apple's systems `uni build` writes these
 * (compiler/src/metallib.rs); elsewhere there is none. */
void *uni_gpu_metallib(void) { return NULL; }
void uni_gpu_metallib_free(void *data) { (void)data; }
#endif

/* Microseconds on the system's clock, since 1970: the timestamps `UNI_UI_TRACE=1` writes
 * (compiler/std/ui.uni), which a harness compares with when it started the process. */
int64_t uni_gpu_clock_us(void) {
    struct timespec ts;
    if (timespec_get(&ts, TIME_UTC) != TIME_UTC) return 0;
    return (int64_t)ts.tv_sec * 1000000 + ts.tv_nsec / 1000;
}

/* Copies `rows` rows of `row_bytes` bytes from `src`, whose rows are `src_stride` bytes apart,
 * to `dst`, packed: the Metal backend's atlas tiles and frame buffers, written into its staging
 * and per-frame buffers (compiler/std/ui/metal.uni). */
void uni_gpu_copy_rows(void *dst, const void *src, int64_t src_stride, int64_t row_bytes, int64_t rows) {
    if (row_bytes <= 0 || rows <= 0) return;
    if (src_stride == row_bytes) {
        memcpy(dst, src, (size_t)(row_bytes * rows));
        return;
    }
    for (int64_t r = 0; r < rows; r++)
        memcpy((char *)dst + r * row_bytes, (const char *)src + r * src_stride, (size_t)row_bytes);
}
