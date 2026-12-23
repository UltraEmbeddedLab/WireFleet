const names: Record<string, string> = {
    anthropic: 'Anthropic',
    openai: 'OpenAI',
    gemini: 'Google Gemini',
    xai: 'xAI',
    'laravel-cloud': 'Laravel Cloud',
    ollama: 'Ollama',
};

/** What people call an AI provider of the server's configuration. */
export function providerName(provider: string) {
    return names[provider] ?? provider;
}
