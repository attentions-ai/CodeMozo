/* How the library is built: what it exports, and what stays in a file. */
#ifndef HAWSER_CONFIG_H
#define HAWSER_CONFIG_H

#ifdef _WIN32
#  define HAWSER_API __declspec(dllexport)
#else
#  define HAWSER_API
#endif

#define local static

#endif
